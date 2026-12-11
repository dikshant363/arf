//! arf-validation: Phase 7 (P7-01/P7-02/P7-03/P7-04).
//!
//! 1. Maestro flow generation from spec workflows (`maestro_flow.rs`)
//! 2. Screenshot pair comparison: pixel + histogram + SSIM-like similarity
//!    with diff-image evidence (`visual.rs`) — pure std, no image deps:
//!    operates on raw RGBA buffers (the CLI/adb layer decodes PNG).
//! 3. Discrepancy repair loop with a bounded budget (`repair.rs`)
//! 4. Confidence & coverage report from the evidence DB (`report.rs`) —
//!    contract: every claim row cites an evidence id or a tool run.
//!
//! Honesty policy (ARCHITECTURE.md §12): no metric is invented; when a
//! comparison cannot run (missing screenshots, no device) the outcome is
//! recorded as Blocked, never as a pass or a fabricated score.

pub mod maestro_flow;
pub mod visual;
pub mod repair;
pub mod report;

pub use maestro_flow::{flow_yaml_for_workflow, FlowGeneration};
pub use repair::{repair_loop, RepairBudget, RepairIteration, RepairOutcome};
pub use report::{coverage_report_json, CoverageRow};
pub use visual::{compare, Comparison, Metrics, PairInput};
