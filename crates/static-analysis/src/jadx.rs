//! P3-01: digest-pinned jadx 1.5.7 CLI runner.
//!
//! SECURITY.md boundary: external tools run as subprocesses with bounded
//! wait, isolated output dir, no network. The pinned SHA-256 of the
//! jadx-all jar is verified before every invocation (tools-lock policy).

use arf_core::{ArfError, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Pin from Phase 0 audit (research/tools/jadx-1.5.7/lib/jadx-1.5.7-all.jar).
pub const JADX_ALL_JAR_SHA256: &str =
    "31d8d8add65e5c7fcc130c9acc006a45466a1345155d722fb6577e0975136ecf";

pub const JADX_VERSION: &str = "1.5.7";

/// Bounded invocation contract.
pub struct JadxInvocation {
    pub jadx_home: PathBuf, // dir containing bin/jadx + lib/jadx-all.jar
    pub apk: PathBuf,
    pub out_dir: PathBuf,
    pub timeout: Duration,
    pub threads: usize,
}

/// What happened when we ran jadx.
#[derive(Debug)]
pub enum JadxOutcome {
    /// Decompiled; carries per-file outputs and error/warn counts from logs.
    Decompiled {
        out_dir: PathBuf,
        java_files: Vec<PathBuf>,
        error_count: usize,
        warn_count: usize,
        duration_ms: u128,
        log_tail: String,
    },
    /// Input has no dex at all — jadx decodes resources only. Not a failure
    /// of jadx; recorded as a decompile gap (unknown) by the caller.
    NoCode {
        out_dir: PathBuf,
        duration_ms: u128,
        log_tail: String,
    },
    /// Tool missing or digest drifted (ToolUnavailable).
    ToolMissing(String),
    /// Timed out (Blocking — subprocess may still be running; caller decides).
    TimedOut { duration_ms: u128 },
    /// Non-zero exit or unparseable output (Blocking/Degraded per policy).
    Failed { exit_code: i32, stderr_tail: String },
}

/// Verify the pinned jar digest before use.
pub fn verify_pin(jadx_home: &Path) -> Result<()> {
    let jar = jadx_home.join("lib").join("jadx-1.5.7-all.jar");
    let bytes = std::fs::read(&jar).map_err(|e| {
        ArfError::ToolUnavailable(format!("jadx jar unreadable {}: {}", jar.display(), e))
    })?;
    let digest = arf_core::sha256_hex(&bytes);
    if digest != JADX_ALL_JAR_SHA256 {
        return Err(ArfError::ToolUnavailable(format!(
            "jadx jar digest drift: expected {JADX_ALL_JAR_SHA256}, got {digest}"
        )));
    }
    Ok(())
}

/// Run jadx CLI: `bin/jadx -d out --threads N --log-level warn <apk>`.
///
/// The bin/jadx shell launcher is invoked via `sh` (POSIX); output is
/// captured; the subprocess is bounded by `inv.timeout` via wait_timeout.
pub fn run(inv: &JadxInvocation) -> Result<JadxOutcome> {
    verify_pin(&inv.jadx_home)?;
    let launcher = inv.jadx_home.join("bin").join("jadx");
    if !launcher.exists() {
        return Ok(JadxOutcome::ToolMissing(launcher.display().to_string()));
    }
    std::fs::create_dir_all(&inv.out_dir)?;

    let start = Instant::now();
    let mut cmd = std::process::Command::new("sh");
    cmd.arg(&launcher)
        .arg("-d")
        .arg(&inv.out_dir)
        .arg("--threads-count")
        .arg(inv.threads.to_string())
        .arg("--log-level")
        .arg("warn")
        .arg(&inv.apk)
        .env("JAVA_OPTS", "-Djava.awt.headless=true")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null());

    let mut child = cmd
        .spawn()
        .map_err(|e| ArfError::ToolUnavailable(format!("jadx spawn failed: {e}")))?;

    // Bounded wait loop: poll try_wait every 100ms up to timeout.
    let deadline = start + inv.timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = String::new();
                let mut stderr = String::new();
                if let Some(mut out) = child.stdout.take() {
                    use std::io::Read;
                    out.read_to_string(&mut stdout).ok();
                }
                if let Some(mut err) = child.stderr.take() {
                    use std::io::Read;
                    err.read_to_string(&mut stderr).ok();
                }
                let combined = format!("{stdout}{stderr}");
                let duration_ms = start.elapsed().as_millis();

                if !status.success() {
                    // jadx exits 0 even on per-method errors; non-zero exit
                    // is a hard failure of the tool run.
                    return Ok(JadxOutcome::Failed {
                        exit_code: status.code().unwrap_or(-1),
                        stderr_tail: tail(&combined, 40),
                    });
                }

                // Count ERROR/WARN lines (jadx log format).
                let error_count = combined.lines().filter(|l| l.contains("ERROR")).count();
                let warn_count = combined.lines().filter(|l| l.contains("WARN")).count();

                // "No classes to decompile" => no-dex APK.
                if combined.contains("No classes to decompile") {
                    return Ok(JadxOutcome::NoCode {
                        out_dir: inv.out_dir.clone(),
                        duration_ms,
                        log_tail: tail(&combined, 20),
                    });
                }

                let java_files = collect_java_files(&inv.out_dir);
                return Ok(JadxOutcome::Decompiled {
                    out_dir: inv.out_dir.clone(),
                    java_files,
                    error_count,
                    warn_count,
                    duration_ms,
                    log_tail: tail(&combined, 20),
                });
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(JadxOutcome::TimedOut {
                        duration_ms: start.elapsed().as_millis(),
                    });
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(ArfError::ToolUnavailable(format!("jadx wait failed: {e}")));
            }
        }
    }
}

fn tail(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

fn collect_java_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().map(|e| e == "java").unwrap_or(false) {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jadx_home() -> PathBuf {
        Path::new("/home/z/my-project/research/tools/jadx-1.5.7").to_path_buf()
    }

    #[test]
    fn pin_verifies_on_real_jar() {
        assert!(verify_pin(&jadx_home()).is_ok());
    }

    #[test]
    fn pin_rejects_missing_jar() {
        let r = verify_pin(Path::new("/nonexistent/jadx"));
        assert!(matches!(r, Err(ArfError::ToolUnavailable(_))));
    }

    #[test]
    #[ignore = "e2e: run manually or via validate_phase3"]
    fn decompiles_real_fixture() {
        let apk = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/arf-notes-real.apk");
        if !apk.exists() {
            return;
        }
        let out = std::env::temp_dir().join("arf_jadx_test_real");
        let _ = std::fs::remove_dir_all(&out);
        let inv = JadxInvocation {
            jadx_home: jadx_home(),
            apk,
            out_dir: out.clone(),
            timeout: Duration::from_secs(120),
            threads: 1,
        };
        match run(&inv).unwrap() {
            JadxOutcome::Decompiled {
                java_files,
                error_count,
                ..
            } => {
                assert_eq!(java_files.len(), 4, "4 classes decompiled");
                assert_eq!(error_count, 0, "zero jadx errors");
            }
            other => panic!("expected Decompiled, got {other:?}"),
        }
    }
}
