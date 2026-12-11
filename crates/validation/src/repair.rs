//! P7-03: bounded discrepancy repair loop.
//!
//! Contract (TASKS.md): "Loop terminates within budget; each iteration
//! recorded; final gaps listed honestly." The loop is driven by a
//! generic gap list: functional discrepancies (failed flows) and visual
//! discrepancies (different pairs). Each iteration runs a `Fix` callback
//! that maps the gap list to (actions taken, gaps resolved) — the
//! callback is supplied by the CLI: today's only fixer is
//! "regenerate the project with the carried unknowns updated"; a gap
//! whose fixer cannot act on it is `unresolvable` and stops consuming
//! budget.

/// One discrepancy fed into the loop.
#[derive(Debug, Clone)]
pub struct Gap {
    /// stable id: workflow_key, screen_key, or pair label
    pub id: String,
    /// "flow-failed" | "visual-diff" | "structural-diff" | "blocked"
    pub kind: String,
    /// observed detail (metrics numbers, failure tail)
    pub detail: String,
}

/// What one fix attempt did.
#[derive(Debug, Clone, Default)]
pub struct FixResult {
    /// actions actually taken (human readable; recorded verbatim)
    pub actions: Vec<String>,
    /// ids of gaps this attempt claims resolved
    pub resolved: Vec<String>,
}

/// One recorded iteration.
#[derive(Debug, Clone)]
pub struct RepairIteration {
    pub index: u32,
    pub gaps_in: Vec<Gap>,
    pub fix: FixResult,
    pub gaps_out: Vec<Gap>,
}

#[derive(Debug, Clone)]
pub struct RepairBudget {
    pub max_iterations: u32,
}

impl Default for RepairBudget {
    fn default() -> Self {
        // small by design: each iteration re-runs generation + build
        RepairBudget { max_iterations: 3 }
    }
}

pub struct RepairOutcome {
    pub iterations: Vec<RepairIteration>,
    /// gaps still open when the loop stopped (budget exhausted or
    /// nothing left / nothing fixable)
    pub unresolved: Vec<Gap>,
    /// why the loop stopped
    pub stop_reason: String,
}

/// Run the loop. `fixer` receives the current gaps and returns what it
/// did plus the NEW gap state (it must not invent resolutions: a gap
/// disappears only because a re-run observed it gone).
pub fn repair_loop(
    initial: Vec<Gap>,
    budget: &RepairBudget,
    mut fixer: impl FnMut(u32, &[Gap]) -> FixResult,
) -> RepairOutcome {
    let mut gaps = initial;
    let mut iterations: Vec<RepairIteration> = Vec::new();
    let mut i: u32 = 0;
    let stop_reason;
    loop {
        if gaps.is_empty() {
            stop_reason = "no open gaps at loop entry".into();
            break;
        }
        if i >= budget.max_iterations {
            stop_reason = format!("budget exhausted ({} iterations)", budget.max_iterations);
            break;
        }
        i += 1;
        let fix = fixer(i, &gaps);
        // recompute the gap state through the fixer (the callback's
        // contract: resolved ids must be re-verified before vanishing)
        let mut next = gaps.clone();
        next.retain(|g| !fix.resolved.contains(&g.id));
        let no_progress = fix.resolved.is_empty() && fix.actions.is_empty();
        iterations.push(RepairIteration {
            index: i,
            gaps_in: gaps.clone(),
            fix: fix.clone(),
            gaps_out: next.clone(),
        });
        if next.is_empty() {
            stop_reason = format!("all gaps resolved after {i} iteration(s)");
            gaps = next;
            break;
        }
        if no_progress {
            stop_reason = format!("fixer made no progress at iteration {i}; remaining gaps are unresolvable in this environment");
            gaps = next;
            break;
        }
        gaps = next;
    }
    RepairOutcome {
        iterations,
        unresolved: gaps,
        stop_reason,
    }
}

/// Serialize a RepairOutcome to JSON (recorded as evidence + report body).
pub fn repair_report_json(out: &RepairOutcome, run_id: &str, generated_at: &str) -> String {
    use arf_core::jsonw::s;
    let mut o = String::from("{\n");
    o.push_str(&format!("  \"run_id\": {},\n", s(run_id)));
    o.push_str(&format!("  \"generated_at\": {},\n", s(generated_at)));
    o.push_str(&format!("  \"stage\": {},\n", s("DISCREPANCY_REPAIR")));
    o.push_str(&format!("  \"iterations\": {},\n", out.iterations.len()));
    o.push_str("  \"loop\": [\n");
    for (k, it) in out.iterations.iter().enumerate() {
        o.push_str("    {\n");
        o.push_str(&format!("      \"index\": {},\n", it.index));
        o.push_str(&format!(
            "      \"gaps_in\": [{}],\n",
            it.gaps_in
                .iter()
                .map(|g| format!("{{\"id\": {}, \"kind\": {}, \"detail\": {}}}", s(&g.id), s(&g.kind), s(&g.detail)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        o.push_str(&format!(
            "      \"actions\": [{}],\n",
            it.fix.actions.iter().map(|a| s(a)).collect::<Vec<_>>().join(", ")
        ));
        o.push_str(&format!(
            "      \"resolved\": [{}],\n",
            it.fix.resolved.iter().map(|r| s(r)).collect::<Vec<_>>().join(", ")
        ));
        o.push_str(&format!(
            "      \"gaps_out\": [{}]\n",
            it.gaps_out
                .iter()
                .map(|g| format!("{{\"id\": {}, \"kind\": {}, \"detail\": {}}}", s(&g.id), s(&g.kind), s(&g.detail)))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        o.push_str(&format!("    }}{}\n", if k + 1 < out.iterations.len() { "," } else { "" }));
    }
    o.push_str("  ],\n");
    o.push_str(&format!("  \"stop_reason\": {},\n", s(&out.stop_reason)));
    o.push_str(&format!(
        "  \"unresolved_gaps\": [{}]\n",
        out.unresolved
            .iter()
            .map(|g| format!("{{\"id\": {}, \"kind\": {}, \"detail\": {}}}", s(&g.id), s(&g.kind), s(&g.detail)))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    o.push_str("}\n");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_resolves_everything_within_budget() {
        let gaps = vec![
            Gap { id: "wf-a".into(), kind: "flow-failed".into(), detail: "assertVisible missed".into() },
            Gap { id: "scr-main".into(), kind: "visual-diff".into(), detail: "ssim 0.61".into() },
        ];
        let out = repair_loop(gaps, &RepairBudget::default(), |i, gs| {
            assert_eq!(i, 1);
            FixResult {
                actions: vec!["regenerated with labels emphasized".into()],
                resolved: gs.iter().map(|g| g.id.clone()).collect(),
            }
        });
        assert!(out.unresolved.is_empty());
        assert_eq!(out.iterations.len(), 1);
        assert!(out.stop_reason.contains("all gaps resolved"));
    }

    #[test]
    fn loop_stops_on_no_progress_and_lists_gaps_honestly() {
        let gaps = vec![
            Gap { id: "wf-b".into(), kind: "blocked".into(), detail: "no device".into() },
        ];
        let out = repair_loop(gaps, &RepairBudget::default(), |_i, _gs| {
            FixResult::default() // fixer can do nothing without a device
        });
        assert_eq!(out.unresolved.len(), 1);
        assert_eq!(out.unresolved[0].id, "wf-b");
        assert!(out.stop_reason.contains("no progress"));
        assert_eq!(out.iterations.len(), 1);
        // the gap is recorded in the iteration, verbatim
        assert_eq!(out.iterations[0].gaps_in[0].detail, "no device");
    }

    #[test]
    fn loop_terminates_at_budget() {
        let gaps = vec![Gap {
            id: "scr-x".into(),
            kind: "visual-diff".into(),
            detail: "ssim 0.4".into(),
        }];
        let mut calls = 0;
        let out = repair_loop(gaps, &RepairBudget { max_iterations: 3 }, |_i, gs| {
            calls += 1;
            FixResult {
                actions: vec![format!("attempt {calls}")],
                resolved: vec![],
            }
        });
        assert_eq!(calls, 3);
        assert_eq!(out.iterations.len(), 3);
        assert!(out.stop_reason.contains("budget exhausted"));
        assert_eq!(out.unresolved.len(), 1);
    }

    #[test]
    fn report_json_carries_every_iteration_and_unresolved() {
        let gaps = vec![Gap { id: "wf-a".into(), kind: "flow-failed".into(), detail: "d1".into() }];
        let out = repair_loop(gaps, &RepairBudget::default(), |_i, gs| FixResult {
            actions: vec!["a1".into()],
            resolved: gs.iter().map(|g| g.id.clone()).collect(),
        });
        let j = repair_report_json(&out, "run-x", "t");
        assert!(j.contains("\"stage\": \"DISCREPANCY_REPAIR\""));
        assert!(j.contains("\"actions\": [\"a1\"]"));
        assert!(j.contains("\"unresolved_gaps\": []"));
        assert!(j.contains("\"iterations\": 1"));
    }
}
