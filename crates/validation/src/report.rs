//! P7-04: confidence & coverage report from the evidence DB.
//!
//! Contract (TASKS.md): "Report generated from evidence DB; contains no
//! unsourced claims (validated by a contract test)."
//!
//! A `CoverageRow` is one metric row per ARCHITECTURE.md §12.2:
//! screen coverage / feature coverage / workflow coverage / visual
//! similarity / functional correctness / crash-free / accessibility /
//! security. Each row carries: numerator/denominator (counts), the value,
//! and the SOURCE — an evidence id, a tool-run id, or the literal
//! blocking unknown. Rows whose source is empty are rejected by
//! `validate_no_unsourced_claims`.

use arf_core::jsonw::s;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct CoverageRow {
    /// metric name, e.g. "screen_coverage"
    pub metric: String,
    /// counted items, e.g. "3/3 screens discovered have a generated Composable"
    pub numerator: u32,
    pub denominator: u32,
    /// 0..1 or None when not computable (blocked)
    pub value: Option<f64>,
    /// evidence id (ev-...) | tool run id | "unknown:<code>" | "blocked:<reason>"
    pub source: String,
    /// human note explaining the number honestly
    pub note: String,
}

/// Coverage-row contract: value must be sourced.
pub fn validate_no_unsourced_claims(rows: &[CoverageRow]) -> Result<(), String> {
    let mut bad = Vec::new();
    for r in rows {
        if r.source.trim().is_empty() {
            bad.push(format!("{}: no source", r.metric));
        }
        if let Some(v) = r.value {
            if !(0.0..=1.0).contains(&v) {
                bad.push(format!("{}: value {} outside 0..1", r.metric, v));
            }
        }
        if r.denominator == 0 && r.value.is_some() {
            bad.push(format!("{}: denominator 0 with a computed value", r.metric));
        }
        if r.numerator > r.denominator {
            bad.push(format!("{}: numerator > denominator", r.metric));
        }
        // a sourced claim must reference an evidence id, an unknown/blocker,
        // or a tool run marker — never free text masquerading as provenance
        let src = r.source.trim();
        let looks_sourced = src.starts_with("ev-")
            || src.starts_with("unknown:")
            || src.starts_with("blocked:")
            || src.starts_with("run-");
        if !looks_sourced {
            bad.push(format!(
                "{}: source '{}' is not an evidence id / unknown / blocker / run id",
                r.metric, src
            ));
        }
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(bad.join("; "))
    }
}

/// Read the run's evidence ledger directory (evidence/<ev-id>/payload.json
/// + record.json pattern from Phase 3) and return the evidence ids that
/// exist on disk. Used to cross-check row sources.
pub fn evidence_ids_on_disk(ev_dir: &Path) -> Vec<String> {
    let mut ids = Vec::new();
    if let Ok(rd) = std::fs::read_dir(ev_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("ev-") {
                ids.push(name);
            }
        }
    }
    ids.sort();
    ids
}

/// Build the report JSON. `rows` must pass the contract first.
pub fn coverage_report_json(
    rows: &[CoverageRow],
    run_id: &str,
    generated_at: &str,
    limitations: &[String],
) -> Result<String, String> {
    validate_no_unsourced_claims(rows)?;
    let mut o = String::from("{\n");
    o.push_str(&format!("  \"schema_version\": {},\n", s("0.1.0")));
    o.push_str(&format!("  \"run_id\": {},\n", s(run_id)));
    o.push_str(&format!("  \"generated_at\": {},\n", s(generated_at)));
    o.push_str(&format!("  \"stage\": {},\n", s("COVERAGE_REPORT")));
    o.push_str("  \"metrics\": [\n");
    for (k, r) in rows.iter().enumerate() {
        let value = match r.value {
            Some(v) => format!("{:.3}", v),
            None => "null".to_string(),
        };
        o.push_str(&format!(
            "    {{\"metric\": {}, \"numerator\": {}, \"denominator\": {}, \"value\": {}, \"source\": {}, \"note\": {}}}{}\n",
            s(&r.metric),
            r.numerator,
            r.denominator,
            value,
            s(&r.source),
            s(&r.note),
            if k + 1 < rows.len() { "," } else { "" }
        ));
    }
    o.push_str("  ],\n");
    o.push_str(&format!(
        "  \"limitations\": [{}]\n",
        limitations.iter().map(|l| s(l)).collect::<Vec<_>>().join(", ")
    ));
    o.push_str("}\n");
    Ok(o)
}

/// ASCII rendering for terminal output (same content, human-friendly).
pub fn coverage_report_text(rows: &[CoverageRow], limitations: &[String]) -> String {
    let mut o = String::from("COVERAGE & CONFIDENCE REPORT\n");
    o.push_str("metric                 value    source                 note\n");
    o.push_str("--------------------------------------------------------------------------------\n");
    for r in rows {
        let val = match r.value {
            Some(v) => format!("{:.2}", v),
            None => " n/a".to_string(),
        };
        o.push_str(&format!(
            "{:<22} {:<7} {:<22} {}\n",
            r.metric, val, r.source, r.note
        ));
    }
    if !limitations.is_empty() {
        o.push_str("\nlimitations:\n");
        for l in limitations {
            o.push_str(&format!(" - {l}\n"));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(metric: &str, n: u32, d: u32, v: Option<f64>, source: &str) -> CoverageRow {
        CoverageRow {
            metric: metric.into(),
            numerator: n,
            denominator: d,
            value: v,
            source: source.into(),
            note: "n".into(),
        }
    }

    #[test]
    fn contract_rejects_unsourced_rows() {
        let err = validate_no_unsourced_claims(&[row("screen_coverage", 3, 3, Some(1.0), "")]);
        assert!(err.unwrap_err().contains("no source"));
        let err2 = validate_no_unsourced_claims(&[row("x", 1, 1, Some(1.0), "made up text")]);
        assert!(err2.unwrap_err().contains("not an evidence id"));
        let err3 = validate_no_unsourced_claims(&[row("x", 1, 1, Some(1.4), "ev-1")]);
        assert!(err3.unwrap_err().contains("outside 0..1"));
        let err4 = validate_no_unsourced_claims(&[row("x", 5, 3, Some(1.0), "ev-1")]);
        assert!(err4.unwrap_err().contains("numerator > denominator"));
    }

    #[test]
    fn contract_accepts_sourced_rows_including_blocked_and_unknown() {
        let rows = vec![
            row("screen_coverage", 3, 3, Some(1.0), "ev-5f83d1e9f058452e"),
            row("workflow_coverage", 0, 2, None, "blocked:no_runtime_device"),
            row("visual_similarity", 0, 1, None, "unknown:runtime_not_run"),
        ];
        assert!(validate_no_unsourced_claims(&rows).is_ok());
    }

    #[test]
    fn report_json_only_emits_when_contract_holds() {
        let rows = vec![row("screen_coverage", 3, 3, Some(1.0), "ev-1")];
        let j = coverage_report_json(&rows, "run-x", "t", &["sandbox has no emulator".to_string()]).unwrap();
        assert!(j.contains("\"screen_coverage\""));
        assert!(j.contains("\"value\": 1.000"));
        assert!(j.contains("\"limitations\": [\"sandbox has no emulator\"]"));
        // unsourced rows refuse to serialize
        let bad = vec![row("x", 1, 1, Some(1.0), "")];
        assert!(coverage_report_json(&bad, "r", "t", &[]).is_err());
    }

    #[test]
    fn text_rendering_lists_all_rows_and_limitations() {
        let rows = vec![
            row("screen_coverage", 3, 3, Some(1.0), "ev-1"),
            row("workflow_coverage", 0, 2, None, "blocked:no_runtime_device"),
        ];
        let t = coverage_report_text(&rows, &["no emulator".to_string()]);
        assert!(t.contains("screen_coverage"));
        assert!(t.contains("workflow_coverage"));
        assert!(t.contains("no emulator"));
    }
}
