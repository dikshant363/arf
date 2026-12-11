//! P4-01: runtime environment probing — `arf doctor`.
//!
//! Each requirement is reported with: name, found/not-found, version when
//! discoverable, digest pin when a pinned artifact exists, and a human note.
//! The report is fully serializable and drives the explore-stage decision.

use std::path::{Path, PathBuf};

/// One probed capability.
#[derive(Debug, Clone)]
pub struct Capability {
    pub name: String,
    pub status: CapabilityStatus,
    pub version: Option<String>,
    pub digest: Option<String>, // sha256 of pinned artifact when applicable
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityStatus {
    Ok,
    Missing,
    /// Present but not usable in this sandbox (e.g. java present, no KVM).
    Unusable(String),
}

impl CapabilityStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CapabilityStatus::Ok => "ok",
            CapabilityStatus::Missing => "missing",
            CapabilityStatus::Unusable(_) => "unusable",
        }
    }
}

/// The full environment report.
#[derive(Debug, Clone, Default)]
pub struct EnvironmentReport {
    pub capabilities: Vec<Capability>,
}

impl EnvironmentReport {
    /// The environment supports runtime capture iff adb AND a device
    /// backend (emulator w/ KVM, or a physical device via adb) exist.
    pub fn runtime_capture_possible(&self) -> bool {
        self.capabilities.iter().any(|c| c.name == "adb" && c.status == CapabilityStatus::Ok)
            && self.device_backend_ok()
    }

    pub fn device_backend_ok(&self) -> bool {
        // Either KVM (emulator possible) or a plugged physical device.
        let kvm = self
            .capabilities
            .iter()
            .any(|c| c.name == "kvm" && c.status == CapabilityStatus::Ok);
        let device = self
            .capabilities
            .iter()
            .any(|c| c.name == "adb-devices" && c.status == CapabilityStatus::Ok);
        kvm || device
    }

    pub fn to_json(&self, generated_at: &str) -> String {
        use arf_core::jsonw::s;
        let mut o = String::from("{\n");
        o.push_str(&format!("  \"schema_version\": {},\n", s("0.1.0")));
        o.push_str(&format!("  \"generated_at\": {},\n", s(generated_at)));
        o.push_str(&format!(
            "  \"runtime_capture_possible\": {},\n",
            self.runtime_capture_possible()
        ));
        o.push_str("  \"capabilities\": [");
        let n = self.capabilities.len();
        for (i, c) in self.capabilities.iter().enumerate() {
            let status_str = match &c.status {
                CapabilityStatus::Unusable(why) => {
                    format!("{{\"state\": {}, \"reason\": {}}}", s("unusable"), s(why))
                }
                st => format!("{{\"state\": {}}}", s(st.as_str())),
            };
            o.push_str(&format!(
                "\n    {{\"name\": {}, \"status\": {}, \"version\": {}, \"digest\": {}, \"note\": {}}}",
                s(&c.name),
                status_str,
                c.version.as_deref().map(s).unwrap_or_else(|| "null".into()),
                c.digest.as_deref().map(s).unwrap_or_else(|| "null".into()),
                s(&c.note)
            ));
            o.push_str(if i + 1 < n { "," } else { "\n  ]\n" });
        }
        o.push_str("}\n");
        o
    }
}

fn which(tool: &str) -> Option<PathBuf> {
    let p = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&p) {
        let cand = dir.join(tool);
        if cand.is_file() {
            // executability: unix
            use std::os::unix::fs::PermissionsExt;
            if let Ok(md) = std::fs::metadata(&cand) {
                if md.permissions().mode() & 0o111 != 0 {
                    return Some(cand);
                }
            }
        }
    }
    None
}

fn file_digest(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| arf_core::sha256_hex(&b))
}

fn run_for_version(cmd: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next()?.trim().to_string();
    if first.is_empty() {
        None
    } else {
        Some(first)
    }
}

/// Probe everything Phase 4 needs. `maestro_home` / `jadx_home` point at
/// the pinned tool installs under research/tools/.
pub fn probe_environment(
    maestro_home: &Path,
    jadx_home: &Path,
) -> EnvironmentReport {
    let mut caps: Vec<Capability> = Vec::new();

    // adb
    match which("adb") {
        Some(p) => {
            let version = run_for_version("adb", &["--version"]);
            // adb present: also need at least one device for capture
            let list = std::process::Command::new("adb")
                .arg("devices")
                .output()
                .ok();
            let has_device = list
                .as_ref()
                .map(|o| {
                    let t = String::from_utf8_lossy(&o.stdout);
                    t.lines().skip(1).any(|l| l.trim_end().ends_with("device") && !l.trim().is_empty())
                })
                .unwrap_or(false);
            caps.push(Capability {
                name: "adb".into(),
                status: CapabilityStatus::Ok,
                version,
                digest: None,
                note: format!("adb found at {}", p.display()),
            });
            caps.push(Capability {
                name: "adb-devices".into(),
                status: if has_device {
                    CapabilityStatus::Ok
                } else {
                    CapabilityStatus::Unusable("no device/emulator attached".into())
                },
                version: None,
                digest: None,
                note: "adb devices list".into(),
            });
        }
        None => {
            caps.push(Capability {
                name: "adb".into(),
                status: CapabilityStatus::Missing,
                version: None,
                digest: None,
                note: "platform-tools not installed on PATH".into(),
            });
            caps.push(Capability {
                name: "adb-devices".into(),
                status: CapabilityStatus::Missing,
                version: None,
                digest: None,
                note: "adb itself missing".into(),
            });
        }
    }

    // KVM (hardware virtualization for the emulator)
    let kvm = Path::new("/dev/kvm");
    if kvm.exists() {
        caps.push(Capability {
            name: "kvm".into(),
            status: CapabilityStatus::Ok,
            version: None,
            digest: None,
            note: "/dev/kvm present — emulator hardware acceleration possible".into(),
        });
    } else {
        caps.push(Capability {
            name: "kvm".into(),
            status: CapabilityStatus::Missing,
            version: None,
            digest: None,
            note: "/dev/kvm absent — emulator cannot run accelerated in this sandbox".into(),
        });
    }

    // Android SDK / emulator binary
    let emu = which("emulator");
    let sdk_dirs: Vec<PathBuf> = vec![
        std::env::var("ANDROID_HOME").map(PathBuf::from).ok().filter(|p| p.exists()).unwrap_or_default(),
        PathBuf::from("/opt/android-sdk"),
        PathBuf::from("/usr/lib/android-sdk"),
    ];
    let sdk_present = emu.is_some() || sdk_dirs.iter().any(|d| d.exists());
    caps.push(Capability {
        name: "android-sdk".into(),
        status: if sdk_present {
            CapabilityStatus::Ok
        } else {
            CapabilityStatus::Missing
        },
        version: None,
        digest: None,
        note: if sdk_present {
            "SDK/emulator binary found".into()
        } else {
            "no ANDROID_HOME, no emulator binary, no /opt/android-sdk".into()
        },
    });

    // maestro (pinned)
    let maestro_jar = maestro_home.join("lib").join("maestro-cli-2.13.0.jar");
    if maestro_jar.exists() {
        let version = run_for_version(
            &format!("{}/bin/maestro", maestro_home.display()),
            &["--version"],
        );
        // env var must be off analytics; note the pin
        let digest = file_digest(&maestro_jar);
        caps.push(Capability {
            name: "maestro".into(),
            status: CapabilityStatus::Ok,
            version: version.or(Some("2.13.0".into())),
            digest,
            note: format!(
                "maestro at {} (MAESTRO_CLI_NO_ANALYTICS=1 enforced by wrapper)",
                maestro_home.display()
            ),
        });
    } else {
        caps.push(Capability {
            name: "maestro".into(),
            status: CapabilityStatus::Missing,
            version: None,
            digest: None,
            note: format!("not found under {}", maestro_home.display()),
        });
    }

    // jadx (pinned; used by static stage, listed for completeness)
    let jadx_jar = jadx_home.join("lib").join("jadx-1.5.7-all.jar");
    if jadx_jar.exists() {
        let digest = file_digest(&jadx_jar);
        caps.push(Capability {
            name: "jadx".into(),
            status: CapabilityStatus::Ok,
            version: Some("1.5.7".into()),
            digest,
            note: format!("jadx at {}", jadx_home.display()),
        });
    } else {
        caps.push(Capability {
            name: "jadx".into(),
            status: CapabilityStatus::Missing,
            version: None,
            digest: None,
            note: format!("not found under {}", jadx_home.display()),
        });
    }

    // java (shared runtime for maestro/jadx)
    match which("java") {
        Some(p) => {
            let version = run_for_version("java", &["-version"])
                .or_else(|| run_for_version("java", &["--version"]));
            // java -version prints to STDERR in JDKs
            let version = version.or_else(|| {
                std::process::Command::new("java")
                    .arg("-version")
                    .output()
                    .ok()
                    .and_then(|o| {
                        String::from_utf8_lossy(&o.stderr)
                            .lines()
                            .next()
                            .map(|l| l.trim().to_string())
                    })
            });
            caps.push(Capability {
                name: "java".into(),
                status: CapabilityStatus::Ok,
                version,
                digest: None,
                note: format!("java at {}", p.display()),
            });
        }
        None => caps.push(Capability {
            name: "java".into(),
            status: CapabilityStatus::Missing,
            version: None,
            digest: None,
            note: "no java on PATH".into(),
        }),
    }

    EnvironmentReport { capabilities: caps }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> EnvironmentReport {
        probe_environment(
            Path::new("/home/z/my-project/research/tools/maestro/maestro"),
            Path::new("/home/z/my-project/research/tools/jadx-1.5.7"),
        )
    }

    #[test]
    fn sandbox_reports_missing_runtime_honestly() {
        // This sandbox has no adb/KVM: doctor must say so, and runtime
        // capture must be impossible — never silently "possible".
        let r = env();
        let adb = r.capabilities.iter().find(|c| c.name == "adb").unwrap();
        assert_eq!(adb.status, CapabilityStatus::Missing);
        let kvm = r.capabilities.iter().find(|c| c.name == "kvm").unwrap();
        assert_eq!(kvm.status, CapabilityStatus::Missing);
        assert!(!r.runtime_capture_possible());
    }

    #[test]
    fn maestro_and_jadx_pins_reported() {
        let r = env();
        let m = r.capabilities.iter().find(|c| c.name == "maestro").unwrap();
        assert_eq!(m.status, CapabilityStatus::Ok);
        assert_eq!(m.version.as_deref(), Some("2.13.0"));
        assert!(m.digest.is_some());
        let j = r.capabilities.iter().find(|c| c.name == "jadx").unwrap();
        assert_eq!(j.status, CapabilityStatus::Ok);
        assert_eq!(
            j.digest.as_deref(),
            Some("31d8d8add65e5c7fcc130c9acc006a45466a1345155d722fb6577e0975136ecf")
        );
    }

    #[test]
    fn json_report_serializes() {
        let r = env();
        let j = r.to_json("2026-12-10T00:00:00Z");
        assert!(j.contains("\"runtime_capture_possible\": false"));
        assert!(j.contains("\"maestro\""));
        assert!(j.contains("\"kvm\""));
    }
}
