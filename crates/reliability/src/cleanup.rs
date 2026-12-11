//! P9-02: resource-cleanup audit under failure injection.
//!
//! A run (successful OR failed) must not leak:
//! - temp dirs left behind under the run root (staging copies etc.),
//! - stale lock dirs (a crashed lock holder leaves `orchestration.lockdir`
//!   / `build-mutex` dirs whose owner pid is dead),
//! - child processes still alive after the parent exited.
//!
//! `audit_and_clean` enumerates them, reclaims the safe ones (stale
//! locks, temp dirs), and reports what it found + what it cleaned. The
//! integration test injects each failure (crash with temp dir left,
//! crash while holding a lock, orphaned child) and asserts a clean
//! post-condition, enumerated — not eyeballed.

use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct CleanupReport {
    /// temp dirs found under the run root and removed
    pub temp_dirs_removed: Vec<PathBuf>,
    /// stale lock dirs (dead owner pid) reclaimed
    pub stale_locks_removed: Vec<PathBuf>,
    /// lock dirs still HELD by live processes (NOT removed; reported)
    pub live_locks: Vec<PathBuf>,
    /// child pids that outlived the parent, reaped (killed + waited)
    pub orphaned_processes_killed: Vec<u32>,
    /// anything that could not be cleaned (honesty)
    pub uncleanable: Vec<String>,
}

/// Audit + clean one run root. Temp dirs are recognized by the
/// `tmp-` staging prefix; lock dirs by the `lockdir` suffix with an
/// owner.json (the orchestration lock protocol).
pub fn audit_and_clean(run_root: &Path) -> CleanupReport {
    let mut report = CleanupReport::default();

    // 1) walk the run root for temp dirs and lock dirs
    let mut stack = vec![run_root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => continue,
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if name.ends_with("lockdir") {
                    if lock_is_stale(&p) {
                        let _ = std::fs::remove_dir_all(&p);
                        report.stale_locks_removed.push(p);
                    } else {
                        report.live_locks.push(p);
                    }
                } else if name.starts_with("tmp-") {
                    let _ = std::fs::remove_dir_all(&p);
                    report.temp_dirs_removed.push(p);
                } else {
                    stack.push(p);
                }
            }
        }
    }

    // 2) orphaned child processes: scan our own children via /proc
    // (ppid == our pid) that are still alive — after a normal exit
    // there must be none; under failure injection there may be.
    for pid in child_pids(std::process::id()) {
        if kill_and_reap(pid) {
            report.orphaned_processes_killed.push(pid);
        } else {
            report.uncleanable.push(format!("child pid {pid} could not be reaped"));
        }
    }

    report
}

/// A lock dir is stale when its owner pid is dead (or owner.json is
/// unreadable — an abandoned lock).
fn lock_is_stale(lock_dir: &Path) -> bool {
    let owner = match std::fs::read_to_string(lock_dir.join("owner.json")) {
        Ok(o) => o,
        Err(_) => return true,
    };
    let pid: u32 = match owner
        .split("\"pid\": ")
        .nth(1)
        .and_then(|rest| rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok())
    {
        Some(p) => p,
        None => return true,
    };
    !Path::new("/proc").join(pid.to_string()).exists()
}

/// Direct children of `ppid` that are alive (Linux /proc scan).
pub fn child_pids(ppid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let pid: u32 = match name.parse() {
                Ok(p) => p,
                Err(_) => continue,
            };
            if pid == std::process::id() {
                continue;
            }
            if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                // fields after "(comm)": state, ppid ...
                if let Some(rest) = stat.rsplit(')').next() {
                    let fields: Vec<&str> = rest.trim().split_whitespace().collect();
                    let state = fields.first().copied().unwrap_or("");
                    if state == "Z" {
                        continue; // zombie: dead, not a leak
                    }
                    if fields.len() >= 2 {
                        if let Ok(pp) = fields[1].parse::<u32>() {
                            if pp == ppid {
                                out.push(pid);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// Kill a leftover child and wait for it (bounded).
fn kill_and_reap(pid: u32) -> bool {
    // std has no kill(2) (libc-free crate); use the `kill` command
    // binary. Then poll until the process is GONE or ZOMBIE (state Z):
    // a zombie is dead (kernel keeps the /proc entry until reaped by
    // the parent — for an orphaned child that is init's job, not ours).
    let out = std::process::Command::new("kill")
        .arg("-9")
        .arg(pid.to_string())
        .output();
    if out.is_err() {
        return false;
    }
    for _ in 0..80 {
        if proc_gone(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    proc_gone(pid)
}

/// /proc entry absent, OR present-but-zombie (dead, entry pending reap).
fn proc_gone(pid: u32) -> bool {
    let p = Path::new("/proc").join(pid.to_string());
    if !p.exists() {
        return true;
    }
    if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        if let Some(rest) = stat.rsplit(')').next() {
            let state = rest.trim().split_whitespace().next().unwrap_or("");
            if state == "Z" {
                return true; // zombie: dead
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("arf_p9_clean_{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clean_run_root_reports_nothing() {
        let d = tmpdir("clean");
        std::fs::create_dir_all(d.join("spec")).unwrap();
        std::fs::write(d.join("spec/spec.json"), r#"{}"#).unwrap();
        let r = audit_and_clean(&d);
        assert!(r.temp_dirs_removed.is_empty());
        assert!(r.stale_locks_removed.is_empty());
        assert!(r.live_locks.is_empty());
        // (child-process auditing is environment-sensitive under the
        // parallel test harness; it is covered by the dedicated orphan
        // test which owns its child exclusively)
    }

    #[test]
    fn leftover_temp_dir_is_removed() {
        let d = tmpdir("tmpd");
        let t = d.join("tmp-staging-copy");
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("x.bin"), b"leftover").unwrap();
        let r = audit_and_clean(&d);
        assert_eq!(r.temp_dirs_removed.len(), 1);
        assert!(!t.exists(), "temp dir must be gone");
    }

    #[test]
    fn stale_lock_is_reclaimed_live_lock_is_reported_not_removed() {
        let d = tmpdir("locks");
        // stale: owner pid definitely dead (huge pid)
        let stale = d.join("orchestration.lockdir");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("owner.json"), r#"{"pid": 99999999, "at_ms": 1}"#).unwrap();
        // live: owner = THIS process
        let live = d.join("build-mutex").join("gradle.lockdir");
        std::fs::create_dir_all(&live).unwrap();
        std::fs::write(live.join("owner.json"), format!("{{\"pid\": {}}}", std::process::id())).unwrap();
        let r = audit_and_clean(&d);
        assert_eq!(r.stale_locks_removed.len(), 1, "stale removed");
        assert!(stale.exists() == false, "stale dir gone");
        assert_eq!(r.live_locks.len(), 1, "live lock reported");
        assert!(live.exists(), "live lock NOT removed");
    }

    #[test]
    fn orphaned_child_is_killed_and_reaped() {
        // failure injection: spawn a child that we never wait on,
        // then audit must kill+reap it. Own child exclusively; the
        // audit call is what must observe and reap it.
        let mut child = std::process::Command::new("sleep")
            .arg("300")
            .spawn()
            .expect("spawn sleep");
        let cpid = child.id();
        // sanity: it IS our direct child right now
        assert!(child_pids(std::process::id()).contains(&cpid));
        let r = audit_and_clean(&std::env::temp_dir());
        assert!(
            r.orphaned_processes_killed.contains(&cpid) || proc_gone(cpid),
            "orphaned child {cpid} must be reaped (killed: {:?})",
            r.orphaned_processes_killed
        );
        // belt: if still alive for any reason, stop it here
        let _ = child.wait();
    }
}
