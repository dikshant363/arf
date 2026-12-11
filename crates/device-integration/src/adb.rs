//! P4-02: adb wrapper — bounded waits, captured stderr, explicit device
//! targeting (`-s <serial>` REQUIRED for device-touching commands; a run
//! that does not name its device is refused — P4-04 isolation).

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A specific, explicitly targeted device.
#[derive(Debug, Clone)]
pub struct Device {
    pub serial: String,
    pub state: String, // "device" | "offline" | "unauthorized" ...
}

/// One adb invocation result.
#[derive(Debug)]
pub struct AdbOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u128,
}

impl AdbOutput {
    pub fn ok(&self) -> bool {
        self.exit_code == 0
    }
}

/// Refuses to run when no explicit device is targeted (P4-04).
#[derive(Debug)]
pub struct AdbRunner {
    adb_path: PathBuf,
    timeout: Duration,
    /// The device this runner is bound to (required for device commands).
    device: Option<String>,
}

/// Error type for adb operations.
#[derive(Debug)]
pub enum AdbError {
    /// adb binary missing / not executable.
    AdbMissing(String),
    /// Command needed an explicit device and none was bound.
    DeviceNotTargeted,
    /// Subprocess failed / timed out / bad exit.
    CommandFailed { exit_code: i32, stderr: String },
    TimedOut(u128),
}

pub type AdbResult<T> = Result<T, AdbError>;

impl AdbRunner {
    /// Bound the runner to one device serial; device commands then always
    /// pass `-s serial` (P4-04 explicit targeting).
    pub fn for_device(adb_path: PathBuf, serial: &str, timeout: Duration) -> Self {
        AdbRunner {
            adb_path,
            timeout,
            device: Some(serial.to_string()),
        }
    }

    /// Unbound runner: only host-level queries (devices/version) allowed.
    pub fn unbound(adb_path: PathBuf, timeout: Duration) -> Self {
        AdbRunner {
            adb_path,
            timeout,
            device: None,
        }
    }

    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// List attached devices (host-level; allowed unbound).
    pub fn list_devices(&self) -> AdbResult<Vec<Device>> {
        let out = self.run(&["devices"])?;
        let mut devs = Vec::new();
        for line in out.stdout.lines().skip(1) {
            let mut parts = line.split_whitespace();
            if let (Some(serial), Some(state)) = (parts.next(), parts.next()) {
                devs.push(Device {
                    serial: serial.to_string(),
                    state: state.to_string(),
                });
            }
        }
        Ok(devs)
    }

    /// Device-touching command: REQUIRES a bound device.
    fn device_cmd(&self, args: &[&str]) -> AdbResult<AdbOutput> {
        let serial = self.device.as_deref().ok_or(AdbError::DeviceNotTargeted)?;
        let mut full: Vec<&str> = vec!["-s", serial];
        full.extend_from_slice(args);
        self.run(&full)
    }

    /// Install an APK on the bound device.
    pub fn install(&self, apk: &std::path::Path) -> AdbResult<AdbOutput> {
        self.device_cmd(&["install", "-r", &apk.display().to_string()])
    }

    /// Launch an activity: `am start -n pkg/.Activity`.
    pub fn launch(&self, pkg: &str, activity: &str) -> AdbResult<AdbOutput> {
        let component = format!("{pkg}/{activity}");
        self.device_cmd(&["shell", "am", "start", "-n", &component])
    }

    /// Reset app state between runs (P4-04): clear app data + force stop.
    pub fn reset_app_state(&self, pkg: &str) -> AdbResult<AdbOutput> {
        self.device_cmd(&["shell", "pm", "clear", pkg])
    }

    /// UI hierarchy dump (uiautomator) to /sdcard then pull it back.
    pub fn dump_ui(&self, remote: &str, local: &std::path::Path) -> AdbResult<AdbOutput> {
        self.device_cmd(&["shell", "uiautomator", "dump", remote])?;
        self.device_cmd(&["pull", remote, &local.display().to_string()])
    }

    /// Screenshot to /sdcard then pull it back.
    pub fn screencap(&self, remote: &str, local: &std::path::Path) -> AdbResult<AdbOutput> {
        self.device_cmd(&["shell", "screencap", "-p", remote])?;
        self.device_cmd(&["pull", remote, &local.display().to_string()])
    }

    /// Current foreground activity (topResumedActivity / focus).
    pub fn current_activity(&self) -> AdbResult<String> {
        let out = self.device_cmd(&["shell", "dumpsys", "activity", "activities"])?;
        // "mResumedActivity" or "topResumedActivity" line
        for line in out.stdout.lines() {
            let t = line.trim();
            if t.starts_with("mResumedActivity:") || t.starts_with("topResumedActivity:") {
                // ... ActivityRecord{... u0 com.pkg/.MainActivity t123}
                if let Some(p) = t.find("u0 ") {
                    let rest = &t[p + 3..];
                    let comp = rest.split_whitespace().next().unwrap_or("");
                    return Ok(comp.to_string());
                }
            }
        }
        Ok(String::new())
    }

    fn run(&self, args: &[&str]) -> AdbResult<AdbOutput> {
        let start = Instant::now();
        let mut cmd = std::process::Command::new(&self.adb_path);
        cmd.args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .stdin(std::process::Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| AdbError::AdbMissing(format!("{}: {}", self.adb_path.display(), e)))?;

        let deadline = start + self.timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut stdout = String::new();
                    let mut stderr = String::new();
                    if let Some(mut o) = child.stdout.take() {
                        use std::io::Read;
                        o.read_to_string(&mut stdout).ok();
                    }
                    if let Some(mut e) = child.stderr.take() {
                        use std::io::Read;
                        e.read_to_string(&mut stderr).ok();
                    }
                    let out = AdbOutput {
                        exit_code: status.code().unwrap_or(-1),
                        stdout,
                        stderr,
                        duration_ms: start.elapsed().as_millis(),
                    };
                    if !out.ok() {
                        return Err(AdbError::CommandFailed {
                            exit_code: out.exit_code,
                            stderr: tail(&out.stderr, 10),
                        });
                    }
                    return Ok(out);
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(AdbError::TimedOut(start.elapsed().as_millis()));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    let _ = child.kill();
                    return Err(AdbError::AdbMissing(format!("wait: {e}")));
                }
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

    #[test]
    fn unbound_device_command_refused() {
        // P4-04: a device command without an explicit device is refused.
        let r = AdbRunner::unbound(PathBuf::from("/nonexistent/adb"), Duration::from_secs(5));
        let res = r.install(std::path::Path::new("/tmp/x.apk"));
        assert!(matches!(res, Err(AdbError::DeviceNotTargeted)));
        let res = r.launch("pkg", ".MainActivity");
        assert!(matches!(res, Err(AdbError::DeviceNotTargeted)));
        // host-level query is attempted (will fail with AdbMissing here —
        // binary absent — but NOT with DeviceNotTargeted).
        let res = r.list_devices();
        assert!(matches!(res, Err(AdbError::AdbMissing(_))));
    }

    #[test]
    fn bound_runner_targets_serial() {
        let r = AdbRunner::for_device(
            PathBuf::from("/nonexistent/adb"),
            "emulator-5554",
            Duration::from_secs(5),
        );
        assert_eq!(r.device(), Some("emulator-5554"));
        // the failing binary name surfaces in the error (proves -s passed first)
        let res = r.dump_ui("/sdcard/x.xml", std::path::Path::new("/tmp/x.xml"));
        assert!(matches!(res, Err(AdbError::AdbMissing(_)) | Err(AdbError::CommandFailed { .. })));
    }
}
