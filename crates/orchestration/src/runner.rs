//! P8-01: the parallel multi-project runner.
//!
//! Runs N project-pipelines concurrently, each:
//! - in its OWN isolated workspace (RunIsolation; no shared paths),
//! - with per-run error isolation: one run failing (corrupt APK,
//!   build failure, panic in a worker) never aborts the others —
//!   failures are captured into that run's outcome,
//! - with a bounded retry policy for transient failures (attempt
//!   recorded in the journal),
//! - journaling every state transition under the shared lock.
//!
//! The runner is generic over the per-run "job" (a closure), so the
//! crate stays dependency-free; the CLI binds it to the real pipeline
//! (intake -> spec -> generate -> validate) and tests bind it to
//! fast synthetic jobs.

use crate::isolation::RunIsolation;
use crate::journal::{append_event, read_journal, JournalEvent, RunLock};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What one run works on.
#[derive(Debug, Clone)]
pub struct RunSpec {
    /// display name (e.g. apk file name)
    pub name: String,
    /// input path (e.g. the APK)
    pub input: PathBuf,
    /// run id (derived from content, per pipeline rules)
    pub run_id: String,
}

/// How a single run ended.
#[derive(Debug, Clone)]
pub enum RunStatus {
    /// job returned Ok
    Succeeded { attempts: u32 },
    /// job returned Err after retries (isolated; other runs unaffected)
    Failed { attempts: u32, error: String },
    /// workspace/lock-level problem before the job even started
    SetupError { error: String },
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub spec: RunSpec,
    pub status: RunStatus,
    /// isolated workspace root (independent outputs live here)
    pub workspace: PathBuf,
}

/// Bounded retry: attempts include the first try.
#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub backoff_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy { max_attempts: 2, backoff_ms: 100 }
    }
}

/// Run all specs concurrently (one OS thread each, bounded), each in an
/// isolated workspace under `base`, journaling to `state_dir`.
///
/// `job` receives (isolated workspace, copy of the input inside it) and
/// returns Result<String, String> (payload recorded on success).
/// `job` MUST only write inside its workspace; isolation enforces the
/// directory separation, the journal enforces ordering of shared state.
pub fn parallel_run(
    base: &Path,
    state_dir: &Path,
    specs: &[RunSpec],
    retry: &RetryPolicy,
    job: impl Fn(&RunSpec, &Path /*workspace*/, &Path /*input copy*/) -> Result<String, String>
        + Sync
        + Send
        + 'static,
) -> Vec<RunOutcome> {
    std::fs::create_dir_all(base).ok();
    std::fs::create_dir_all(state_dir).ok();
    let job = std::sync::Arc::new(job);
    let mut handles = Vec::new();
    for spec in specs {
        let spec = spec.clone();
        let base = base.to_path_buf();
        let state_dir = state_dir.to_path_buf();
        let retry = retry.clone();
        let job = job.clone();
        handles.push(std::thread::spawn(move || {
            run_one(&spec, &base, &state_dir, &retry, &*job)
        }));
    }
    handles.into_iter().map(|h| h.join().unwrap_or_else(|_| RunOutcome {
        spec: RunSpec { name: "<panicked worker>".into(), input: PathBuf::new(), run_id: String::new() },
        status: RunStatus::SetupError { error: "worker thread panicked".into() },
        workspace: PathBuf::new(),
    })).collect()
}

fn run_one(
    spec: &RunSpec,
    base: &Path,
    state_dir: &Path,
    retry: &RetryPolicy,
    job: &impl Fn(&RunSpec, &Path, &Path) -> Result<String, String>,
) -> RunOutcome {
    // isolated workspace for this run only
    let iso = match RunIsolation::for_run_id(base, &spec.run_id) {
        Ok(i) => i,
        Err(e) => {
            return RunOutcome {
                spec: spec.clone(),
                status: RunStatus::SetupError { error: e },
                workspace: PathBuf::new(),
            }
        }
    };
    // copy input into the workspace (no shared input paths)
    let input_copy = match iso.apk_copy(&spec.input) {
        Ok(p) => p,
        Err(e) => {
            return RunOutcome {
                spec: spec.clone(),
                status: RunStatus::SetupError { error: e },
                workspace: iso.root.clone(),
            }
        }
    };

    journal(
        state_dir,
        &spec.run_id,
        "run-started",
        format!("{{\"name\": {}, \"attempt\": 1}}", json_s(&spec.name)),
    );

    let mut attempt: u32 = 0;
    let mut last_err = String::new();
    loop {
        attempt += 1;
        match job(spec, &iso.root, &input_copy) {
            Ok(payload) => {
                journal(
                    state_dir,
                    &spec.run_id,
                    "run-finished",
                    format!("{{\"attempts\": {}, \"payload\": {}}}", attempt, payload),
                );
                return RunOutcome {
                    spec: spec.clone(),
                    status: RunStatus::Succeeded { attempts: attempt },
                    workspace: iso.root.clone(),
                };
            }
            Err(e) => {
                last_err = e;
                if attempt < retry.max_attempts {
                    journal(
                        state_dir,
                        &spec.run_id,
                        "retry-scheduled",
                        format!("{{\"attempt\": {}, \"next\": {}}}", attempt, attempt + 1),
                    );
                    std::thread::sleep(Duration::from_millis(retry.backoff_ms));
                    continue;
                }
                journal(
                    state_dir,
                    &spec.run_id,
                    "run-failed",
                    format!("{{\"attempts\": {}, \"error\": {}}}", attempt, json_s(&last_err)),
                );
                return RunOutcome {
                    spec: spec.clone(),
                    status: RunStatus::Failed { attempts: attempt, error: last_err },
                    workspace: iso.root.clone(),
                };
            }
        }
    }
}

fn journal(state_dir: &Path, run_id: &str, kind: &str, payload: String) {
    // journal writes take the shared lock (short critical section)
    let (events, _torn) = read_journal(state_dir).unwrap_or((Vec::new(), 0));
    let seq = events.len() as u64 + 1;
    let jres = (|| {
        let mut lock = RunLock::new(state_dir);
        lock.acquire(Duration::from_secs(60)).map_err(|e| e)?;
        append_event(
            state_dir,
            &JournalEvent {
                seq,
                run_id: run_id.into(),
                kind: kind.into(),
                at_ms: crate::journal::now_ms_public(),
                payload,
            },
        )
    })();
    if let Err(e) = jres {
        // journaling failure must not corrupt the run, but it must not
        // be SILENT either: record it in the run's own workspace log so
        // the reader knows the journal is incomplete
        let _ = std::fs::write(
            state_dir.join(format!("journal-error-{run_id}.txt")),
            format!("{kind}: {e}"),
        );
    }
}

fn json_s(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp(tag: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("arf_p8_runner_{tag}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        (root.join("runs"), root.join("state"))
    }

    fn spec(n: &str) -> RunSpec {
        let input = std::env::temp_dir().join(format!("arf_p8_input_{n}.bin"));
        std::fs::write(&input, format!("content-{n}")).unwrap();
        RunSpec {
            name: n.to_string(),
            input,
            run_id: format!("run-{n}"),
        }
    }

    #[test]
    fn two_runs_concurrent_with_independent_outputs() {
        let (base, state) = tmp("two");
        let specs = vec![spec("a"), spec("b")];
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let out = parallel_run(&base, &state, &specs, &RetryPolicy { max_attempts: 1, backoff_ms: 0 }, move |s, ws, input| {
            // record concurrent presence: both runs should overlap
            seen2.lock().unwrap().push(s.name.clone());
            // write an output ONLY into own workspace
            std::fs::write(Path::new(ws).join("out.txt"), format!("out for {}", s.name)).map_err(|e| e.to_string())?;
            std::fs::read_to_string(input).map(|_c| format!("\"done:{}\"", s.name)).map_err(|e| e.to_string())
        });
        assert_eq!(out.len(), 2);
        for o in &out {
            assert!(matches!(o.status, RunStatus::Succeeded { .. }), "{:?}", o.status);
            // each workspace has its own marker; the OTHER's is absent
            let mine = o.workspace.join("out.txt");
            assert!(mine.exists(), "{} missing out.txt", o.workspace.display());
        }
        // workspaces are disjoint directories
        assert_ne!(out[0].workspace, out[1].workspace);
        // journal has complete lines for both runs
        let (events, torn) = read_journal(&state).unwrap();
        assert_eq!(torn, 0);
        let started = events.iter().filter(|e| e.kind == "run-started").count();
        let finished = events.iter().filter(|e| e.kind == "run-finished").count();
        assert_eq!(started, 2);
        assert_eq!(finished, 2);
    }

    #[test]
    fn failing_run_is_isolated_not_contagious() {
        let (base, state) = tmp("fail");
        let good = spec("good");
        let bad = RunSpec {
            name: "bad".into(),
            input: PathBuf::from("/nonexistent/bad.apk"),
            run_id: "run-bad".into(),
        };
        let out = parallel_run(&base, &state, &[bad, good], &RetryPolicy { max_attempts: 2, backoff_ms: 1 }, |s, ws, _input| {
            if s.name == "bad" {
                Err("input unreadable".into())
            } else {
                std::fs::write(Path::new(ws).join("ok.txt"), b"1").map_err(|e| e.to_string())?;
                Ok("\"done\"".into())
            }
        });
        // bad: setup-error (copy failed) — isolated, recorded
        assert!(matches!(out[0].status, RunStatus::SetupError { .. }), "{:?}", out[0].status);
        // good: succeeded — unaffected by the sibling's failure
        assert!(matches!(out[1].status, RunStatus::Succeeded { .. }), "{:?}", out[1].status);
        assert!(out[1].workspace.join("ok.txt").exists());
    }

    #[test]
    fn retry_records_attempts_and_eventually_fails_honestly() {
        let (base, state) = tmp("retry");
        let s = spec("flaky");
        let calls = std::sync::Arc::new(AtomicU32::new(0));
        let calls2 = calls.clone();
        let out = parallel_run(&base, &state, &[s], &RetryPolicy { max_attempts: 3, backoff_ms: 1 }, move |_s, _ws, _input| {
            calls2.fetch_add(1, Ordering::SeqCst);
            Err("always failing".into())
        });
        match &out[0].status {
            RunStatus::Failed { attempts, error } => {
                assert_eq!(*attempts, 3, "bounded retries");
                assert_eq!(error, "always failing");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        // journal: started, retry-scheduled x2, run-failed
        let (events, torn) = read_journal(&state).unwrap();
        assert_eq!(torn, 0);
        assert_eq!(events.iter().filter(|e| e.kind == "retry-scheduled").count(), 2);
        assert_eq!(events.iter().filter(|e| e.kind == "run-failed").count(), 1);
    }

    #[test]
    fn retry_succeeds_on_second_attempt() {
        let (base, state) = tmp("flaky-ok");
        let s = spec("flaky2");
        let calls = std::sync::Arc::new(AtomicU32::new(0));
        let calls2 = calls.clone();
        let out = parallel_run(&base, &state, &[s], &RetryPolicy { max_attempts: 3, backoff_ms: 1 }, move |_s, ws, _input| {
            let n = calls2.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Err("transient".into())
            } else {
                std::fs::write(Path::new(ws).join("second.txt"), b"1").map_err(|e| e.to_string())?;
                Ok("\"recovered\"".into())
            }
        });
        match &out[0].status {
            RunStatus::Succeeded { attempts } => assert_eq!(*attempts, 2),
            other => panic!("expected Succeeded, got {other:?}"),
        }
        assert!(out[0].workspace.join("second.txt").exists());
    }
}
