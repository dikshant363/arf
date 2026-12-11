//! P9-01: stage-aware resume.
//!
//! The rule that makes kill-and-resume safe: a stage is DONE iff its
//! marker artifact exists AND parses as JSON (a torn/truncated marker
//! from a mid-write crash means NOT DONE — the stage re-runs). Stages
//! whose inputs' own markers vanished are re-run too (plan is derived
//! from disk truth, not memory).

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Intake,
    Spec,
    Generate,
    Validate,
}

impl Stage {
    pub const ALL: [Stage; 4] = [Stage::Intake, Stage::Spec, Stage::Generate, Stage::Validate];
    pub fn name(&self) -> &'static str {
        match self {
            Stage::Intake => "intake",
            Stage::Spec => "spec",
            Stage::Generate => "generate",
            Stage::Validate => "validate",
        }
    }
    /// marker artifact paths (relative to the run dir) proving DONE.
    pub fn markers(&self) -> &'static [&'static str] {
        match self {
            Stage::Intake => &["inventory.json"],
            // spec stage marker is spec.json itself (static-report.json
            // belongs to the standalone `arf static` command; run_spec
            // embeds its own jadx pass and does not write it)
            Stage::Spec => &["spec/spec.json"],
            Stage::Generate => &["generated/settings.gradle.kts", "build-report.json"],
            Stage::Validate => &["coverage-report.json", "maestro-flows"],
        }
    }
}

#[derive(Debug, Clone)]
pub enum StageState {
    /// marker present and parses as JSON (dirs: exists non-empty)
    Done,
    /// marker missing, or present but corrupt/torn (crash mid-write)
    NotDone,
}

/// Probe one marker: JSON files must PARSE (torn tail fails parsing),
/// directories must exist non-empty. This is the corrupted-state guard.
fn marker_ok(run_dir: &Path, marker: &str) -> bool {
    let p = run_dir.join(marker);
    if !p.exists() {
        return false;
    }
    if p.is_dir() {
        // dir marker: non-empty = at least one entry
        std::fs::read_dir(&p).map(|mut rd| rd.next().is_some()).unwrap_or(false)
    } else if marker.ends_with(".json") {
        // JSON markers must PARSE (torn tail from a mid-write crash
        // fails parsing -> stage re-runs instead of trusting garbage)
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        crate::json_parses(&text)
    } else {
        // non-JSON markers (gradle settings, yaml...): present = done
        true
    }
}

/// Reconstruct the stage progress of a run dir from disk truth.
pub fn stage_state(run_dir: &Path) -> Vec<(Stage, StageState)> {
    Stage::ALL
        .iter()
        .map(|&s| {
            let done = s.markers().iter().all(|m| marker_ok(run_dir, m));
            (
                s,
                if done { StageState::Done } else { StageState::NotDone },
            )
        })
        .collect()
}

/// What to run on resume: every stage from the first not-done one on
/// (later stages can't be trusted if an earlier one re-runs: generate
/// rewrites generated/, so validate must re-run too — even if its own
/// markers survived).
#[derive(Debug, Clone)]
pub struct StagePlan {
    pub to_run: Vec<Stage>,
}

impl StagePlan {
    pub fn plan(run_dir: &Path) -> StagePlan {
        let states = stage_state(run_dir);
        let first_incomplete = states
            .iter()
            .position(|(_, st)| !matches!(st, StageState::Done))
            .unwrap_or(states.len());
        let to_run = Stage::ALL[first_incomplete..].to_vec();
        StagePlan { to_run }
    }

    /// stages already complete on disk (for reporting/resume summary)
    pub fn completed(run_dir: &Path) -> Vec<Stage> {
        stage_state(run_dir)
            .into_iter()
            .filter(|(_, st)| matches!(st, StageState::Done))
            .map(|(s, _)| s)
            .collect()
    }
}

/// expose the marker list for the resume summary/harness
pub fn stage_markers(run_dir: &Path) -> Vec<(Stage, Vec<String>)> {
    stage_state(run_dir)
        .into_iter()
        .map(|(s, _)| (s, s.markers().iter().map(|m| m.to_string()).collect()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("arf_p9_resume_{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn empty_run_dir_plans_all_four_stages() {
        let d = tmpdir("empty");
        let plan = StagePlan::plan(&d);
        assert_eq!(plan.to_run.len(), 4);
        assert_eq!(plan.to_run[0], Stage::Intake);
        assert_eq!(plan.to_run[3], Stage::Validate);
    }

    #[test]
    fn done_intake_skips_only_intake() {
        let d = tmpdir("intake");
        std::fs::write(d.join("inventory.json"), r#"{"package":"x"}"#).unwrap();
        let plan = StagePlan::plan(&d);
        assert_eq!(plan.to_run.len(), 3);
        assert_eq!(plan.to_run[0], Stage::Spec);
    }

    #[test]
    fn torn_marker_counts_as_not_done_stage_reruns() {
        // crash mid-write: truncated JSON marker
        let d = tmpdir("torn");
        std::fs::write(d.join("inventory.json"), r#"{"package": "x""#).unwrap(); // no closing brace
        let states = stage_state(&d);
        assert!(matches!(states[0].1, StageState::NotDone), "torn marker must not count as done");
        let plan = StagePlan::plan(&d);
        assert!(plan.to_run.contains(&Stage::Intake));
    }

    #[test]
    fn all_done_plans_nothing() {
        let d = tmpdir("full");
        std::fs::write(d.join("inventory.json"), r#"{}"#).unwrap();
        std::fs::create_dir_all(d.join("spec")).unwrap();
        std::fs::write(d.join("spec/spec.json"), r#"{}"#).unwrap();
        std::fs::create_dir_all(d.join("generated")).unwrap();
        std::fs::write(d.join("generated/settings.gradle.kts"), "//s").unwrap();
        std::fs::write(d.join("build-report.json"), r#"{}"#).unwrap();
        std::fs::write(d.join("coverage-report.json"), r#"{}"#).unwrap();
        std::fs::create_dir_all(d.join("maestro-flows")).unwrap();
        std::fs::write(d.join("maestro-flows/f.yaml"), "f").unwrap();
        let plan = StagePlan::plan(&d);
        assert!(plan.to_run.is_empty(), "everything done -> nothing to run: {:?}", plan.to_run);
        assert_eq!(StagePlan::completed(&d).len(), 4);
    }

    #[test]
    fn later_marker_without_earlier_ones_still_reruns_everything_from_gap() {
        // validate done but intake missing (partial state from a weird
        // crash): plan must NOT skip intake
        let d = tmpdir("gap");
        std::fs::write(d.join("coverage-report.json"), r#"{}"#).unwrap();
        std::fs::create_dir_all(d.join("maestro-flows")).unwrap();
        std::fs::write(d.join("maestro-flows/f.yaml"), "f").unwrap();
        let plan = StagePlan::plan(&d);
        assert_eq!(plan.to_run.len(), 4, "gap stages re-run from the first hole");
    }

    #[test]
    fn empty_dir_marker_is_not_done() {
        let d = tmpdir("emptymarker");
        std::fs::create_dir_all(d.join("maestro-flows")).unwrap(); // empty dir
        std::fs::write(d.join("coverage-report.json"), r#"{}"#).unwrap();
        let states = stage_state(&d);
        assert!(matches!(states[3].1, StageState::NotDone), "empty dir marker not done");
    }
}
