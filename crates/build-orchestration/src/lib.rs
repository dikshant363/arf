//! arf-build-orchestration: P6-03.
//!
//! Run the Gradle build for a generated project and capture evidence:
//! - build log (stdout+stderr) -> evidence payload
//! - APK artifact digest when the build succeeds
//! - honest failure records when it does not
//!
//! Exit codes follow the ARF policy: 0 build, 1 bad-args, 2 tool-missing
//! (gradle), 3 build failed (blocking), 4 SDK env missing.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct BuildRequest<'a> {
    pub project_dir: &'a Path,
    pub gradle_bin: &'a Path,
    pub android_home: &'a Path,
    pub task: &'a str, // ":app:assembleDebug"
    pub timeout: Duration,
}

#[derive(Debug)]
pub enum BuildOutcome {
    Success {
        apk_path: PathBuf,
        apk_sha256: String,
        apk_bytes: u64,
        log_tail: String,
    },
    Failed {
        exit_code: i32,
        log_tail: String,
    },
    ToolMissing(String),
    TimedOut {
        waited_ms: u128,
        log_tail: String,
    },
    EnvMissing {
        what: String,
        detail: String,
    },
}

/// Where the debug APK lands for this template.
pub fn apk_path(project_dir: &Path) -> PathBuf {
    project_dir.join("app/build/outputs/apk/debug/app-debug.apk")
}

/// Run the build. `env_gradle_user_home` isolates the dependency cache per
/// machine user (keeps builds hermetic and repeatable).
pub fn run(req: &BuildRequest, gradle_user_home: &Path) -> BuildOutcome {
    if !req.gradle_bin.exists() {
        return BuildOutcome::ToolMissing(req.gradle_bin.display().to_string());
    }
    if !req.project_dir.join("settings.gradle.kts").exists() {
        return BuildOutcome::EnvMissing {
            what: "generated project".into(),
            detail: format!("no settings.gradle.kts under {}", req.project_dir.display()),
        };
    }

    let log_file = gradle_user_home.join("last-build.log");
    let output = Command::new(req.gradle_bin)
        .arg(req.task)
        .arg("--no-daemon")
        .arg("--warning-mode")
        .arg("all")
        .current_dir(req.project_dir)
        .env("ANDROID_HOME", req.android_home)
        .env("GRADLE_USER_HOME", gradle_user_home)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output();

    let output = match output {
        Ok(o) => o,
        Err(e) => {
            return BuildOutcome::EnvMissing {
                what: "gradle spawn".into(),
                detail: e.to_string(),
            }
        }
    };

    let mut log = String::new();
    log.push_str(&String::from_utf8_lossy(&output.stdout));
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::write(&log_file, &log);
    let tail = || tail_of(&log, 40);

    let code = output.status.code().unwrap_or(-1);

    if code == 0 {
        let apk = apk_path(req.project_dir);
        if let Ok(bytes) = std::fs::read(&apk) {
            let sha = arf_core::sha256_hex(&bytes);
            return BuildOutcome::Success {
                apk_path: apk.clone(),
                apk_sha256: sha,
                apk_bytes: bytes.len() as u64,
                log_tail: tail(),
            };
        }
        // build "succeeded" but no APK: report honestly, never fabricate
        return BuildOutcome::Failed {
            exit_code: code,
            log_tail: format!(
                "BUILD exited 0 but the expected APK is missing at {} — build \
                 configuration did not produce the expected artifact",
                apk.display()
            ),
        };
    }
    BuildOutcome::Failed {
        exit_code: code,
        log_tail: tail(),
    }
}

fn timeout_of(_o: &std::process::Output) -> Option<()> {
    // Command::output() has no timeout; a hard timeout is enforced by the
    // caller (CLI) if needed. Kept as a hook for the async runner.
    None
}

fn tail_of(log: &str, lines: usize) -> String {
    let ls: Vec<&str> = log.lines().collect();
    let start = ls.len().saturating_sub(lines);
    ls[start..].join("\n")
}

/// Serialize a build outcome into build-report.json (no schema yet: v0.1
/// internal shape; schemas/build-report.schema.json lands with Phase 7).
pub fn build_report_json(
    outcome: &BuildOutcome,
    run_id: &str,
    generated_at: &str,
    project_dir: &Path,
) -> String {
    use arf_core::jsonw::s;
    let status = match outcome {
        BuildOutcome::Success { .. } => "succeeded",
        BuildOutcome::Failed { .. } => "failed",
        BuildOutcome::ToolMissing(_) => "tool_missing",
        BuildOutcome::TimedOut { .. } => "timed_out",
        BuildOutcome::EnvMissing { .. } => "env_missing",
    };
    let mut o = String::new();
    o.push_str("{\n");
    o.push_str(&format!("  \"run_id\": {},\n", s(run_id)));
    o.push_str(&format!("  \"generated_at\": {},\n", s(generated_at)));
    o.push_str(&format!("  \"stage\": {},\n", s("APK_BUILD")));
    o.push_str(&format!("  \"project_dir\": {},\n", s(&project_dir.display().to_string())));
    o.push_str(&format!("  \"status\": {},\n", s(status)));
    match outcome {
        BuildOutcome::Success {
            apk_path,
            apk_sha256,
            apk_bytes,
            log_tail,
        } => {
            o.push_str(&format!(
                "  \"apk\": {{\"path\": {}, \"sha256\": {}, \"bytes\": {}}},\n",
                s(&apk_path.display().to_string()),
                s(apk_sha256),
                apk_bytes
            ));
            o.push_str(&format!("  \"log_tail\": {}\n", s(log_tail)));
        }
        BuildOutcome::Failed {
            exit_code,
            log_tail,
        } => {
            o.push_str(&format!("  \"exit_code\": {},\n", exit_code));
            o.push_str(&format!("  \"log_tail\": {}\n", s(log_tail)));
        }
        BuildOutcome::ToolMissing(p) => {
            o.push_str(&format!("  \"detail\": {}\n", s(p)));
        }
        BuildOutcome::TimedOut { waited_ms, log_tail } => {
            o.push_str(&format!("  \"waited_ms\": {},\n", waited_ms));
            o.push_str(&format!("  \"log_tail\": {}\n", s(log_tail)));
        }
        BuildOutcome::EnvMissing { what, detail } => {
            o.push_str(&format!(
                "  \"detail\": {}, \"what\": {}\n",
                s(detail),
                s(what)
            ));
        }
    }
    o.push_str("}\n");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_gradle_is_tool_missing() {
        let req = BuildRequest {
            project_dir: Path::new("/nonexistent-project"),
            gradle_bin: Path::new("/nonexistent-gradle"),
            android_home: Path::new("/opt/android-sdk"),
            task: ":app:assembleDebug",
            timeout: Duration::from_secs(60),
        };
        match run(&req, Path::new("/tmp/arf-bo-test")) {
            BuildOutcome::ToolMissing(p) => assert!(p.contains("nonexistent-gradle")),
            other => panic!("expected ToolMissing, got {other:?}"),
        }
    }

    #[test]
    fn missing_project_is_env_missing() {
        // gradle bin exists (any executable), project does not
        let req = BuildRequest {
            project_dir: Path::new("/nonexistent-project"),
            gradle_bin: Path::new("/bin/true"),
            android_home: Path::new("/opt/android-sdk"),
            task: ":app:assembleDebug",
            timeout: Duration::from_secs(60),
        };
        match run(&req, Path::new("/tmp/arf-bo-test")) {
            BuildOutcome::EnvMissing { what, .. } => assert!(what.contains("project")),
            other => panic!("expected EnvMissing, got {other:?}"),
        }
    }

    #[test]
    fn report_json_shapes() {
        let o = BuildOutcome::Failed {
            exit_code: 1,
            log_tail: "x".into(),
        };
        let j = build_report_json(&o, "run-x", "2026-12-10T00:00:00Z", Path::new("/p"));
        assert!(j.contains("\"status\": \"failed\""));
        let o2 = BuildOutcome::Success {
            apk_path: PathBuf::from("/p/app-debug.apk"),
            apk_sha256: "a".repeat(64),
            apk_bytes: 1234,
            log_tail: "ok".into(),
        };
        let j2 = build_report_json(&o2, "run-x", "2026-12-10T00:00:00Z", Path::new("/p"));
        assert!(j2.contains("\"sha256\""));
        assert!(j2.contains("1234"));
    }
}
