//! arf-orchestration: Phase 8 (P8-01) — multi-project run isolation.
//!
//! What this crate provides:
//! - `RunIsolation`: per-run workspace directories derived from the run
//!   id (never shared paths), with a lock protocol for the shared
//!   orchestrator state.
//! - `RunLock`: advisory inter-process lock (fcntl flock on a lockfile)
//!   guarding the shared orchestration journal. This plays the role
//!   TASKS.md assigns to "SQLite locking": a serialized, crash-safe
//!   writer protocol around one shared database file. Instead of
//!   pulling in a SQLite engine (offline-first: zero external deps per
//!   ARCHITECTURE.md §12), the journal is an append-only JSONL
//!   transaction log (WAL-style) guarded by the flock: writers
//!   append complete lines only while holding the lock, readers
//!   tolerate a trailing partial line (torn-write recovery).
//! - `ParallelRunner`: N concurrent runs, each in its own workspace
//!   root, with per-run error isolation (one failed/corrupt APK never
//!   aborts the others) and retry policy (bounded attempts, recorded).
//! - Journal replay: `read_journal` tolerates torn tails and reports
//!   what it dropped — honesty first.

pub mod isolation;
pub mod journal;
pub mod runner;

pub use isolation::{run_dir_for, RunIsolation, WORKSPACE_ROOT_DEFAULT};
pub use journal::{append_event, read_journal, JournalEvent, RunLock};
pub use runner::{parallel_run, RetryPolicy, RunOutcome, RunSpec, RunStatus};
