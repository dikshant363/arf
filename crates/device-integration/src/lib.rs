//! arf-device-integration: Phase 4 runtime environment.
//!
//! P4-01: environment probing (`doctor`) — adb, KVM, Android SDK, maestro,
//! jadx — each reported with version + digest + status. Honest by design:
//! a missing capability is reported `missing`, never fabricated.
//!
//! P4-02/P4-04: adb wrapper with bounded wait, error capture, explicit
//! device targeting, and isolation rules (network-off default, per-run
//! reset contract). When no device is attached, `explore` blocks with a
//! `blocked_by_environment` outcome — the Phase 4 exit criterion says no
//! fake data when a device is unavailable; the stage blocks and records.

pub mod adb;
pub mod doctor;
pub mod explore;
pub mod isolation;
pub mod maestro;

pub use adb::{AdbRunner, Device as AdbDevice};
pub use doctor::{Capability, CapabilityStatus, EnvironmentReport};
pub use explore::{ExploreOutcome, ScreenCapture};
pub use isolation::IsolationRules;
pub use maestro::{MaestroRunner, MaestroRun};
