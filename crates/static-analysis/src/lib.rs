//! arf-static-analysis: STATIC_ANALYSIS stage (Phase 3).
//!
//! P3-01 jadx runner (digest-pinned, bounded, output-captured),
//! P3-02 decompiled-source parsing (classes, activities, navigation, data layer),
//! P3-03 unknowns ledger with severity grading.

pub mod jadx;
pub mod sources;
pub mod report;

pub use jadx::{JadxInvocation, JadxOutcome};
pub use report::{Severity, StaticReport, Unknown};
pub use sources::{ClassInfo, SourcesScan};
