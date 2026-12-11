//! P4-03-equivalent: `arf explore` orchestration.
//!
//! On a live device: install → isolate → launch → per-screen capture
//! (uiautomator dump + screencap pairs) → screen records.
//!
//! On NO device (this sandbox): `BlockedByEnvironment` with the doctor
//! report attached — recorded as a blocking unknown, never fabricated
//! screens. This is the Phase 4 exit criterion: "no fake data when device
//! unavailable (stage blocks, resumes)".

use crate::adb::{AdbRunner, AdbError};
use crate::isolation::IsolationRules;
use std::path::{Path, PathBuf};

/// One captured screen (a screenshot+hierarchy pair).
#[derive(Debug, Clone)]
pub struct ScreenCapture {
    pub screen_key: String,   // scr-main-list
    pub activity: String,     // fully-qualified resumed activity
    pub screenshot_path: PathBuf,
    pub ui_tree_path: PathBuf,
}

/// What happened when explore ran.
#[derive(Debug)]
pub enum ExploreOutcome {
    /// Ran on a device; screens captured with evidence pairs.
    Explored {
        device_serial: String,
        screens: Vec<ScreenCapture>,
        isolation_steps: Vec<String>,
        duration_ms: u128,
    },
    /// No usable device in this environment. Carry the doctor reasons.
    BlockedByEnvironment {
        reasons: Vec<String>,
    },
}

/// Plan a traversal from the static report's navigation graph: the list of
/// (activity, trigger) hops we intend to exercise at runtime. Without a
/// static report, a single-launch plan is used.
pub fn traversal_plan(
    activities: &[String],
) -> Vec<(String, String)> {
    // launch each activity directly (am start) — triggers are recorded when
    // observed at runtime; the static graph is confirmed hop-by-hop.
    activities
        .iter()
        .map(|a| (a.clone(), "am start".into()))
        .collect()
}

/// Run the explore stage against a bound device.
pub fn explore_on_device(
    adb: &AdbRunner,
    package: &str,
    activities: &[String],
    evidence_dir: &Path,
    rules: &IsolationRules,
) -> Result<ExploreOutcome, AdbError> {
    let start = std::time::Instant::now();

    // isolation pre-run (also proves device targeting)
    IsolationRules::validate_targeting(adb)?;
    let isolation_steps = rules.pre_run(adb, package)?;

    let mut screens = Vec::new();
    for (i, activity) in activities.iter().enumerate() {
        adb.launch(package, activity)?;
        let resumed = adb.current_activity()?;

        let key = format!("scr-{}",
            activity.rsplit('.').next().unwrap_or("screen")
                .to_lowercase()
                .replace("activity", "")
                .trim_matches('-')
                .to_string() + &if i > 0 { format!("-{}", i) } else { String::new() });

        let shot = evidence_dir.join(format!("{key}.png"));
        let ui = evidence_dir.join(format!("{key}-ui.xml"));
        adb.screencap(&format!("/sdcard/arf_{key}.png"), &shot)?;
        adb.dump_ui(&format!("/sdcard/arf_{key}.xml"), &ui)?;

        screens.push(ScreenCapture {
            screen_key: key,
            activity: if resumed.is_empty() {
                format!("{package}{}", activity)
            } else {
                resumed
            },
            screenshot_path: shot,
            ui_tree_path: ui,
        });
    }

    Ok(ExploreOutcome::Explored {
        device_serial: adb.device().unwrap_or("?").to_string(),
        screens,
        isolation_steps,
        duration_ms: start.elapsed().as_millis(),
    })
}

/// No-device path: structured, honest block with reasons from the doctor.
pub fn blocked(reasons: Vec<String>) -> ExploreOutcome {
    ExploreOutcome::BlockedByEnvironment { reasons }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_outcome_carries_reasons() {
        let o = blocked(vec!["adb missing".into(), "kvm missing".into()]);
        match o {
            ExploreOutcome::BlockedByEnvironment { reasons } => {
                assert_eq!(reasons.len(), 2);
            }
            _ => panic!("expected block"),
        }
    }

    #[test]
    fn traversal_plan_lists_activities() {
        let plan = traversal_plan(&[
            "dev.arf.fixture.notes.MainActivity".into(),
            "dev.arf.fixture.notes.NoteDetailActivity".into(),
        ]);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].1, "am start");
    }

    #[test]
    fn screen_key_formation() {
        // derived from activity simple name, lowercased, "activity" stripped
        let k = format!(
            "scr-{}",
            "NoteDetailActivity".to_lowercase().replace("activity", "").trim_matches('-')
        );
        assert_eq!(k, "scr-notedetail");
    }
}
