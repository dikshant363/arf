//! arf-reliability: Phase 9 — crash/resume hardening, resource-cleanup
//! audit, and reproducible-build comparison.
//!
//! P9-01 — stage model: the pipeline is four stages, each leaving a
//! marker artifact in the run directory:
//!
//!   intake    -> inventory.json
//!   spec      -> spec/spec.json (+ static/static-report.json)
//!   generate  -> generated/ + build-report.json
//!   validate  -> coverage-report.json (+ maestro-flows/, repair-report.json)
//!
//! `stage_state` reconstructs progress from the artifacts on disk:
//! a stage is DONE only when its marker EXISTS and parses (JSON) — a
//! truncated/corrupt marker (crash mid-write) counts as NOT done, so
//! resume re-runs it rather than trusting a half-written file.
//! `StagePlan::plan` returns which stages to skip and which to re-run;
//! the CLI replays this before doing work, so killing the process at
//! ANY stage boundary and re-invoking completes the run from where it
//! stopped, without corrupted state.
//!
//! P9-02 — cleanup audit: `cleanup::audit_and_clean` enumerates
//! leaked resources after a (failed) run: temp dirs under the run
//! root, stale lock dirs, orphaned child processes from our process
//! group — each verified under failure injection in tests.
//!
//! P9-03 — reproducibility: `repro::canonical_report` strips the
//! documented nondeterministic fields (timestamps) from a report JSON
//! so two clean runs can be digest-compared.

pub mod cleanup;
pub mod repro;
pub mod resume;

pub use repro::canonical_report;

/// Minimal JSON-syntax check (no serde): counts braces/brackets and
/// string state; a torn tail (unbalanced / unterminated string) fails.
/// Good enough for crash-marker probing where the writer emits one
/// pretty-printed object per file.
pub fn json_parses(text: &str) -> bool {
    let mut depth = 0i64;
    let mut in_str = false;
    let mut esc = false;
    let mut started = false;
    for ch in text.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' | '[' => {
                depth += 1;
                started = true;
            }
            '}' | ']' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    started && depth == 0 && !in_str
}

pub use resume::{stage_markers, stage_state, Stage, StagePlan, StageState};
