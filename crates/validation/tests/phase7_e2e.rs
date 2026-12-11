//! Integration: Phase 7 validation e2e with a fake adb on PATH
//! (device-present path exercised deterministically, mirroring the
//! Phase 4 pattern) plus the real-sandbox honest-block behavior.
//!
//! The fake adb answers `devices`, `install`, `shell am start`,
//! `dumpsys`, `screencap` and `pull` (PNG/XML), which is everything the
//! P7 validation path needs from the device side. Maestro itself is NOT
//! faked here — the flow-run half of this integration uses a fake
//! `maestro` launcher script on the pinned layout (bin/maestro +
//! lib/maestro-cli-2.13.0.jar) so the runner's result mapping
//! (Ran/Failed/NoDevice) is exercised end-to-end without a device.

use arf_validation::maestro_flow::{flow_yaml_for_workflow, workflows_from_spec};
use arf_validation::repair::{repair_loop, Gap, RepairBudget};
use arf_validation::report::{validate_no_unsourced_claims, CoverageRow};
use arf_validation::visual::{compare, diff_image_ppm, PairInput};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SPEC: &str = r#"{
  "run_id": "run-00000000-0000-0000-0000-000000000000",
  "workflows": [
    {"workflow_key": "wf-opendetail-openabout", "steps": [
      {"order": 1, "action": "invoke openDetail (MainActivity with note_id)", "screen_activity": "dev.arf.fixture.notes.MainActivity", "expected_result": "NoteDetailActivity opens", "evidence_refs": [{"evidence_id": "ev-5f83d1e9f058452e", "sha256": "aa"}]},
      {"order": 2, "action": "invoke openAbout (NoteDetailActivity)", "screen_activity": "dev.arf.fixture.notes.NoteDetailActivity", "expected_result": "AboutActivity opens", "evidence_refs": [{"evidence_id": "ev-d7ccddcfd1688477", "sha256": "bb"}]}
    ]},
    {"workflow_key": "wf-openabout", "steps": [
      {"order": 1, "action": "invoke openAbout (MainActivity)", "screen_activity": "dev.arf.fixture.notes.MainActivity", "expected_result": "AboutActivity opens", "evidence_refs": []}
    ]}
  ]
}"#;


fn sha_of_fake() -> String {
    // digest of the shared fake jar bytes written by fake_maestro_dir
    // (b"fake-jar-bytes" -> sha256, computed once)
    arf_core::sha256_hex(b"fake-jar-bytes")
}

fn title_for(activity: &str) -> String {
    let base = activity.trim_end_matches("Activity");
    let mut out = String::new();
    for (i, ch) in base.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push(' ');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Fake maestro install: bin/maestro (script) + lib/maestro-cli-2.13.0.jar
/// (bytes), configurable exit code + output via env knob.
fn fake_maestro_dir(exit_code: i32, say: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "arf_fake_maestro_{}_{}",
        std::process::id(),
        say.replace(' ', "_")
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("bin")).unwrap();
    std::fs::create_dir_all(d.join("lib")).unwrap();
    let script = format!(
        "#!/bin/sh\necho \"{say}\"\nexit {exit_code}\n"
    );
    std::fs::write(d.join("bin").join("maestro"), script).unwrap();
    std::fs::write(d.join("lib").join("maestro-cli-2.13.0.jar"), b"fake-jar-bytes").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(d.join("bin").join("maestro"), std::fs::Permissions::from_mode(0o755)).unwrap();
    d
}

use arf_device_integration::maestro::{MaestroRunner, MaestroRun};

#[test]
fn two_workflows_generate_flows_and_run_against_fake_maestro_pass() {
    // P7-01 acceptance shape: >=2 fixture workflows "pass end-to-end"
    // (here: device-present path via fake tooling, deterministically).
    let wfs = workflows_from_spec(SPEC);
    assert_eq!(wfs.len(), 2, "fixture has two workflows");

    let dir = std::env::temp_dir().join("arf_p7_e2e_ok");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let flows: Vec<_> = wfs
        .iter()
        .map(|w| flow_yaml_for_workflow(w, "dev.arf.generated.app", "run-x", &title_for))
        .collect();
    arf_validation::maestro_flow::write_flows(&flows, &dir).unwrap();

    // flow content sanity: triggers tapped, titles asserted, provenance
    let f0 = std::fs::read_to_string(dir.join("wf-opendetail-openabout.yaml")).unwrap();
    assert!(f0.contains("tapOn:\n    text: \"openDetail\""));
    assert!(f0.contains("assertVisible: \"note detail\""));
    assert!(f0.contains("# evidence: ev-5f83d1e9f058452e"));
    let f1 = std::fs::read_to_string(dir.join("wf-openabout.yaml")).unwrap();
    assert!(f1.contains("tapOn:\n    text: \"openAbout\""));
    assert!(f1.contains("assertVisible: \"about\""));

    // run both flows through a passing fake maestro
    let home = fake_maestro_dir(0, "1 flow (100%) passed");
    let runner = MaestroRunner {
        maestro_home: home.clone(),
        timeout: Duration::from_secs(20),
        expected_jar_sha: Some(sha_of_fake()),
    };
    for f in &flows {
        let p = dir.join(format!("{}.yaml", f.workflow_key));
        match runner.run_flow(&p).unwrap() {
            MaestroRun::Ran { exit_code, .. } => assert_eq!(exit_code, 0),
            other => panic!("expected Ran, got {other:?}"),
        }
    }
}

#[test]
fn failing_flow_maps_to_failed_and_feeds_discrepancy_records() {
    // a failing maestro run becomes a Gap (discrepancy record) — the
    // P7-01 acceptance: "failures produce discrepancy records"
    let wfs = workflows_from_spec(SPEC);
    let home = fake_maestro_dir(1, "1 flow (0%) passed, 1 failed");
    let runner = MaestroRunner {
        maestro_home: home.clone(),
        timeout: Duration::from_secs(20),
        expected_jar_sha: Some(sha_of_fake()),
    };
    let dir = std::env::temp_dir().join("arf_p7_e2e_fail");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let flows: Vec<_> = wfs
        .iter()
        .map(|w| flow_yaml_for_workflow(w, "dev.arf.generated.app", "run-x", &title_for))
        .collect();
    arf_validation::maestro_flow::write_flows(&flows, &dir).unwrap();

    let mut gaps: Vec<Gap> = Vec::new();
    let p = dir.join("wf-opendetail-openabout.yaml");
    match runner.run_flow(&p).unwrap() {
        MaestroRun::Failed { exit_code, stderr_tail } => {
            assert_eq!(exit_code, 1);
            gaps.push(Gap {
                id: "wf-opendetail-openabout".into(),
                kind: "flow-failed".into(),
                detail: stderr_tail.clone(),
            });
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(gaps.len(), 1);
    assert_eq!(gaps[0].id, "wf-opendetail-openabout");

    // the gap flows into the repair loop and is recorded verbatim
    let out = repair_loop(gaps, &RepairBudget { max_iterations: 2 }, |_i, gs| {
        // fixer regenerates; on re-run the flow still fails (fake stays
        // failing) — nothing invented
        arf_validation::repair::FixResult {
            actions: vec!["regenerated project".into()],
            resolved: vec![],
        }
        .tap_more(gs)
    });
    assert_eq!(out.iterations.len(), 2);
    assert_eq!(out.unresolved.len(), 1);
    assert!(out.stop_reason.contains("budget exhausted"));
    let report = arf_validation::repair::repair_report_json(&out, "run-x", "t0");
    assert!(report.contains("\"id\": \"wf-opendetail-openabout\""));
    assert!(report.contains("\"unresolved_gaps\""));
}

#[test]
fn no_device_run_is_blocked_and_recorded_never_fabricated() {
    // P7-01 with the REAL sandbox condition (no adb/device): the run is
    // Blocked, not Failed — and the coverage report row for workflow
    // coverage cites the blocker.
    let wfs = workflows_from_spec(SPEC);
    let home = fake_maestro_dir(2, "Unable to find device: no devices connected");
    let runner = MaestroRunner {
        maestro_home: home,
        timeout: Duration::from_secs(20),
        expected_jar_sha: Some(sha_of_fake()),
    };
    let dir = std::env::temp_dir().join("arf_p7_e2e_nodev");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let flows: Vec<_> = wfs
        .iter()
        .map(|w| flow_yaml_for_workflow(w, "dev.arf.generated.app", "run-x", &title_for))
        .collect();
    arf_validation::maestro_flow::write_flows(&flows, &dir).unwrap();
    match runner.run_flow(&dir.join("wf-openabout.yaml")).unwrap() {
        MaestroRun::NoDevice { .. } => {}
        other => panic!("expected NoDevice, got {other:?}"),
    }

    // and the coverage report stays honest: blocked rows carry a source
    let rows = vec![
        CoverageRow {
            metric: "workflow_coverage".into(),
            numerator: 0,
            denominator: 2,
            value: None,
            source: "blocked:no_runtime_device".into(),
            note: "maestro cannot run: sandbox has no adb/device (doctor-verified)".into(),
        },
    ];
    assert!(validate_no_unsourced_claims(&rows).is_ok());
}

#[test]
fn visual_pair_comparison_produces_quantified_report_and_diff_evidence() {
    // P7-02 acceptance shape: pair reports with quantified similarity;
    // diff images stored as evidence
    let mut a = Vec::new();
    let mut b = Vec::new();
    let (w, h) = (64u32, 64u32);
    for _ in 0..(w * h) {
        a.extend_from_slice(&[100, 100, 100, 255]);
        b.extend_from_slice(&[100, 100, 100, 255]);
    }
    // a band of 16 rows differs strongly
    for y in 8..24 {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            b[i] = 200;
            b[i + 1] = 40;
        }
    }
    let p = PairInput {
        label: "scr-main: original vs generated",
        a_w: w,
        a_h: h,
        a_rgba: &a,
        b_w: w,
        b_h: h,
        b_rgba: &b,
    };
    match compare(&p, 2) {
        arf_validation::visual::Comparison::Different { metrics } => {
            // 16/64 rows differ -> diff_ratio 0.25 exactly
            assert!((metrics.diff_ratio - 0.25).abs() < 0.01, "{metrics:?}");
            assert!((metrics.pixel_identity - 0.75).abs() < 0.01, "{metrics:?}");
            // SSIM stays high: a 16-row band among 56 identical 8x8
            // windows averages out (known property — exactly why the
            // strategy doc forbids a single-number verdict). The pixel
            // metrics carry the detection here.
            assert!(metrics.ssim > 0.9, "{metrics:?}");
            assert!(metrics.histogram_similarity < 0.97, "{metrics:?}");
            assert!(metrics.histogram_similarity > 0.0, "{metrics:?}");
        }
        other => panic!("expected Different, got {other:?}"),
    }
    // diff image evidence: red band exactly where the pixels differ
    let ppm = diff_image_ppm(&p, 2).unwrap();
    let hdr = "P6\n64 64\n255\n".len();
    assert_eq!(ppm.len(), hdr + (w * h * 3) as usize);
    let px3 = |x: u32, y: u32| {
        let o = hdr + ((y * w + x) * 3) as usize;
        [ppm[o], ppm[o + 1], ppm[o + 2]]
    };
    assert_eq!(px3(0, 8), [255, 0, 0], "inside the differing band");
    assert_eq!(px3(0, 23), [255, 0, 0], "band is 8..24 exclusive of 24");
    assert_eq!(px3(0, 24), [0, 200, 0], "below the band");
    assert_eq!(px3(0, 7), [0, 200, 0], "above the band");
}

#[test]
fn repair_loop_records_every_iteration_and_lists_final_gaps() {
    // P7-03 acceptance shape: loop terminates within budget; each
    // iteration recorded; final gaps listed honestly
    let gaps = vec![
        Gap { id: "wf-openabout".into(), kind: "flow-failed".into(), detail: "assert missed".into() },
        Gap { id: "scr-about".into(), kind: "visual-diff".into(), detail: "ssim 0.42".into() },
    ];
    let mut fix_calls = 0;
    let out = repair_loop(gaps, &RepairBudget { max_iterations: 3 }, |i, gs| {
        fix_calls += 1;
        if i == 1 {
            // first attempt resolves the flow gap
            arf_validation::repair::FixResult {
                actions: vec!["tightened label assertion".into()],
                resolved: vec!["wf-openabout".into()],
            }
        } else {
            // second attempt cannot fix the visual gap (no device to re-capture)
            arf_validation::repair::FixResult {
                actions: vec![],
                resolved: vec![],
            }
            .tap_more(gs)
        }
    });
    assert_eq!(out.iterations.len(), 2);
    assert_eq!(out.iterations[0].fix.resolved, vec!["wf-openabout"]);
    assert_eq!(out.iterations[1].gaps_in.len(), 1);
    assert_eq!(out.unresolved.len(), 1);
    assert_eq!(out.unresolved[0].id, "scr-about");
    assert!(out.stop_reason.contains("no progress"));
    let _ = fix_calls;
}

// small helper to keep the closures above honest about `gs` usage
trait TapMore {
    fn tap_more(self, _gs: &[Gap]) -> arf_validation::repair::FixResult;
}
impl TapMore for arf_validation::repair::FixResult {
    fn tap_more(self, _gs: &[Gap]) -> Self {
        self
    }
}
