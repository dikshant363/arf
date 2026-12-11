//! Integration: Phase 4 environment + isolation behavior (TASKS.md
//! P4-01..P4-04) using a fake adb on PATH so the device-present path is
//! exercised deterministically; the real sandbox (no adb) is covered by
//! the honest-block tests below.

use arf_device_integration::adb::{AdbError, AdbRunner};
use arf_device_integration::doctor::{probe_environment, CapabilityStatus};
use arf_device_integration::isolation::IsolationRules;
use arf_device_integration::maestro::{verify_pin, MaestroRun, MaestroRunner};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn fake_adb_dir() -> PathBuf {
    // unique per caller (test name + pid + atomic counter): parallel tests
    // never share the executable file (avoids "Text file busy" races)
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let caller = std::thread::current().name().map(|n| n.to_string()).unwrap_or_default();
    let seq = SEQ.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!(
        "arf_fake_adb_{}_{}_{caller}_{seq}",
        std::process::id(),
        caller
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let script = r#"#!/bin/sh
case "$1" in
  --version) echo "Version 1.4.2-fake"; exit 0;;
  devices)
    echo "List of devices attached"
    echo "emulator-5554	device"
    exit 0;;
esac
if [ "$1" = "-s" ]; then
  SER="$2"; shift 2
  case "$1" in
    install) echo "Success"; exit 0;;
    shell)
      case "$2" in
        am) echo "Starting: Intent { cmp=... }"; exit 0;;
        pm) echo "Success"; exit 0;;
        dumpsys) echo "  mResumedActivity: ActivityRecord{123 u0 dev.arf.fixture.notes/.MainActivity t42}"; exit 0;;
        screencap) exit 0;;
        uiautomator) exit 0;;
      esac
      ;;
    pull)
      REM="$2"; LOC="$3"
      case "$REM" in
        *.png) printf '\x89PNG\r\n\x1a\n0000000000IHDR0000000000000000000IEND\xaeB`\x82' > "$LOC";;
        *.xml) printf '<?xml version="1.0" ?><hierarchy rotation="0"><node/></hierarchy>' > "$LOC";;
      esac
      exit 0;;
  esac
fi
exit 0
"#;
    let p = d.join("adb");
    std::fs::write(&p, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    d
}

fn with_fake_adb<T>(f: impl FnOnce() -> T) -> T {
    let dir = fake_adb_dir();
    let old_path = std::env::var("PATH").unwrap_or_default();
    std::env::set_var("PATH", format!("{}:{}", dir.display(), old_path));
    let r = f();
    std::env::set_var("PATH", old_path);
    r
}

/// P4-01: the real sandbox honestly reports no adb/kvm.
/// Only meaningful where adb is genuinely absent (the dev sandbox this
/// project was built in). On hosts WITH adb — e.g. GitHub runners, which
/// ship android platform-tools — the honest finding is `Ok`, so the test
/// asserts the *honesty* (status matches reality) instead of hardcoding
/// `Missing`.
#[test]
fn real_sandbox_doctor_is_honest() {
    let r = probe_environment(
        Path::new("/home/z/my-project/research/tools/maestro/maestro"),
        Path::new("/home/z/my-project/research/tools/jadx-1.5.7"),
    );
    let adb = r.capabilities.iter().find(|c| c.name == "adb").unwrap();
    let adb_on_path = which("adb").is_some();
    assert_eq!(
        adb.status,
        if adb_on_path { CapabilityStatus::Ok } else { CapabilityStatus::Missing }
    );
    let kvm = r.capabilities.iter().find(|c| c.name == "kvm").unwrap();
    assert_eq!(kvm.status, CapabilityStatus::Missing);
    assert!(!r.runtime_capture_possible() || adb_on_path);
}

/// Minimal `which` for the honesty check above (std-only).
fn which(bin: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(bin);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// P4-01: with adb + a device on PATH, doctor flips to possible.
#[test]
fn fake_adb_environment_becomes_possible() {
    with_fake_adb(|| {
        let r = probe_environment(
            Path::new("/home/z/my-project/research/tools/maestro/maestro"),
            Path::new("/home/z/my-project/research/tools/jadx-1.5.7"),
        );
        let adb = r.capabilities.iter().find(|c| c.name == "adb").unwrap();
        assert_eq!(adb.status, CapabilityStatus::Ok);
        assert_eq!(adb.version.as_deref(), Some("Version 1.4.2-fake"));
        let devices = r.capabilities.iter().find(|c| c.name == "adb-devices").unwrap();
        assert_eq!(devices.status, CapabilityStatus::Ok);
        assert!(r.device_backend_ok());
    });
}

/// P4-04: unbound runner refuses device commands.
#[test]
fn explicit_targeting_enforced() {
    let dir = fake_adb_dir();
    let r = AdbRunner::unbound(dir.join("adb"), Duration::from_secs(10));
    // host-level query fine
    let devs = r.list_devices().unwrap();
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0].serial, "emulator-5554");
    assert_eq!(devs[0].state, "device");
    // device command refused without binding
    match r.install(Path::new("/tmp/x.apk")) {
        Err(AdbError::DeviceNotTargeted) => {}
        other => panic!("expected DeviceNotTargeted, got {other:?}"),
    }
}

/// P4-02: bound runner performs the full capture chain against fake adb.
#[test]
fn bound_runner_capture_chain() {
    let dir = fake_adb_dir();
    let r = AdbRunner::for_device(dir.join("adb"), "emulator-5554", Duration::from_secs(10));
    assert!(r.install(Path::new("/tmp/x.apk")).is_ok());
    assert!(r.launch("dev.arf.fixture.notes", ".MainActivity").is_ok());

    // current activity parses the dumpsys line
    let act = r.current_activity().unwrap();
    assert_eq!(act, "dev.arf.fixture.notes/.MainActivity");

    // screencap + ui dump produce local files
    let cap = dir.join("caps");
    std::fs::create_dir_all(&cap).unwrap();
    let shot = cap.join("s.png");
    let ui = cap.join("s.xml");
    assert!(r.screencap("/sdcard/s.png", &shot).is_ok());
    assert!(r.dump_ui("/sdcard/s.xml", &ui).is_ok());
    assert!(shot.exists() && ui.exists());
}

/// P4-04: isolation defaults + pre-run reset executes pm clear.
#[test]
fn isolation_pre_run_resets_app() {
    let dir = fake_adb_dir();
    let r = AdbRunner::for_device(dir.join("adb"), "emulator-5554", Duration::from_secs(10));
    let rules = IsolationRules::default();
    assert!(rules.network_off);
    assert!(rules.reset_between_runs);
    let steps = rules.pre_run(&r, "dev.arf.fixture.notes").unwrap();
    assert!(steps.iter().any(|s| s.contains("pm clear")));
    assert!(steps.iter().any(|s| s.contains("network-off")));
}

/// P4-03: maestro pin verifies on the real install; a flow without a
/// device records NoDevice/Failed — never Ran. Skipped when the pinned
/// install is absent (fresh checkout / CI): the pin contract is only
/// checkable where the tool exists.
#[test]
fn maestro_pin_and_no_device_flow() {
    let home = PathBuf::from("/home/z/my-project/research/tools/maestro/maestro");
    if !home.join("lib").join("maestro-cli-2.13.0.jar").exists() {
        eprintln!("maestro install missing; skipping pin + no-device flow");
        return;
    }
    assert!(verify_pin(&home).is_ok());
    let runner = MaestroRunner {
        maestro_home: home,
        timeout: Duration::from_secs(180),
        expected_jar_sha: None,
    };
    let flow = std::env::temp_dir().join("arf_probe_flow.yaml");
    std::fs::write(&flow, "appId: dev.arf.fixture.notes\n---\n- launchApp\n").unwrap();
    match runner.run_flow(&flow).unwrap() {
        MaestroRun::NoDevice { .. } | MaestroRun::Failed { .. } => {}
        other => panic!("sandbox without device must not report Ran: {other:?}"),
    }
}
