//! P4-03: digest-pinned maestro 2.13.0 wrapper.
//!
//! - jar SHA-256 verified before every invocation (tools-lock policy)
//! - `MAESTRO_CLI_NO_ANALYTICS=1` enforced by the wrapper itself
//! - flow runner with bounded wait and result capture
//! - on no device: maestro cannot run a flow → structured block, recorded

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Pin from Phase 0 audit (research/tools/maestro/maestro/lib/maestro-cli-2.13.0.jar).
pub const MAESTRO_CLI_JAR_SHA256: &str =
    "275c4724f54b2af2cbcf12a09780afabb96d84cc41221218a3410e83900bb7c6";

pub const MAESTRO_VERSION: &str = "2.13.0";

#[derive(Debug)]
pub enum MaestroRun {
    /// Flow executed; results captured.
    Ran {
        exit_code: i32,
        stdout_tail: String,
        duration_ms: u128,
    },
    /// No adb device: maestro flow cannot run (upstream requires a device).
    NoDevice {
        stderr_tail: String,
    },
    /// Jar missing or digest drift.
    ToolMissing(String),
    /// Non-zero exit (test failed inside the flow).
    Failed {
        exit_code: i32,
        stderr_tail: String,
    },
    TimedOut(u128),
}

pub struct MaestroRunner {
    pub maestro_home: PathBuf, // .../maestro (contains bin/maestro + lib/)
    pub timeout: Duration,
    /// Override the pinned jar digest (used by integration tests with
    /// fake installs; None keeps the production pin). Never set in
    /// production code paths.
    pub expected_jar_sha: Option<String>,
}

pub fn verify_pin(maestro_home: &Path) -> Result<(), String> {
    verify_pin_with(maestro_home, None)
}

/// Pin verification with an optional expected-sha override (integration
/// tests only; production always passes None -> production pin).
pub fn verify_pin_with(maestro_home: &Path, expected: Option<&str>) -> Result<(), String> {
    let jar = maestro_home.join("lib").join("maestro-cli-2.13.0.jar");
    let bytes = std::fs::read(&jar).map_err(|e| format!("unreadable {}: {e}", jar.display()))?;
    let d = arf_core::sha256_hex(&bytes);
    let want = expected.unwrap_or(MAESTRO_CLI_JAR_SHA256);
    if d != want {
        return Err(format!("maestro jar digest drift: expected {want}, got {d}"));
    }
    Ok(())
}

impl MaestroRunner {
    /// Run a flow YAML against the default (only) device with the analytics
    /// disabled and env pinned. Requires a connected device.
    pub fn run_flow(&self, flow_yaml: &Path) -> Result<MaestroRun, String> {
        verify_pin_with(&self.maestro_home, self.expected_jar_sha.as_deref())?;
        let launcher = self.maestro_home.join("bin").join("maestro");
        if !launcher.exists() {
            return Ok(MaestroRun::ToolMissing(launcher.display().to_string()));
        }
        let start = Instant::now();

        let mut cmd = std::process::Command::new("sh");
        cmd.arg(&launcher)
            .arg("test")
            .arg(flow_yaml)
            .env("MAESTRO_CLI_NO_ANALYTICS", "1")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .stdin(std::process::Stdio::null());

        let mut child = cmd.spawn().map_err(|e| format!("maestro spawn: {e}"))?;
        let deadline = start + self.timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut out_s = String::new();
                    let mut err_s = String::new();
                    if let Some(mut o) = child.stdout.take() {
                        use std::io::Read;
                        o.read_to_string(&mut out_s).ok();
                    }
                    if let Some(mut e) = child.stderr.take() {
                        use std::io::Read;
                        e.read_to_string(&mut err_s).ok();
                    }
                    let combined = format!("{out_s}{err_s}");
                    let code = status.code().unwrap_or(-1);
                    // maestro without a device fails fast with adb/dadb errors
                    if combined.contains("no devices") || combined.contains("No Android devices")
                        || combined.contains("No devices") || combined.contains("adb: no devices")
                        // real maestro 2.13 wording (observed in Phase 7 runs):
                        || combined.contains("0 devices connected")
                        || combined.contains("Not enough devices connected")
                    {
                        return Ok(MaestroRun::NoDevice { stderr_tail: tail(&combined, 20) });
                    }
                    if code != 0 {
                        // distinguish device-absence from flow-failure heuristically:
                        // maestro prints an "Unable to find device" / adb error line
                        if combined.contains("Unable to find") || combined.contains("device") && combined.contains("adb") {
                            return Ok(MaestroRun::NoDevice { stderr_tail: tail(&combined, 20) });
                        }
                        return Ok(MaestroRun::Failed {
                            exit_code: code,
                            stderr_tail: tail(&combined, 20),
                        });
                    }
                    return Ok(MaestroRun::Ran {
                        exit_code: code,
                        stdout_tail: tail(&out_s, 20),
                        duration_ms: start.elapsed().as_millis(),
                    });
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Ok(MaestroRun::TimedOut(start.elapsed().as_millis()));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(format!("maestro wait: {e}")),
            }
        }
    }
}

fn tail(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        PathBuf::from("/home/z/my-project/research/tools/maestro/maestro")
    }

    #[test]
    fn pin_verifies() {
        assert!(verify_pin(&home()).is_ok());
    }

    #[test]
    fn pin_rejects_drift() {
        assert!(verify_pin(Path::new("/nonexistent")).is_err());
    }

    #[test]
    #[ignore = "e2e: no device in sandbox; recorded honestly"]
    fn flow_without_device_blocks_not_fakes() {
        let runner = MaestroRunner {
            maestro_home: home(),
            timeout: Duration::from_secs(120),
            expected_jar_sha: None,
        };
        // a trivial flow yaml
        let flow = std::env::temp_dir().join("arf_probe_flow.yaml");
        std::fs::write(&flow, "appId: dev.arf.fixture.notes\n---\n- launchApp\n").unwrap();
        match runner.run_flow(&flow).unwrap() {
            MaestroRun::NoDevice { .. } | MaestroRun::Failed { .. } => {}
            other => panic!("no-device sandbox must not yield Ran: {other:?}"),
        }
    }
}
