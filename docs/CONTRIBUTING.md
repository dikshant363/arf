# CONTRIBUTING.md

Small, verified steps. The repo is std-only Rust (ADR-002) — keep it that way.

## Ground rules

1. **No external Rust dependencies.** `Cargo.toml` has no crates.io
   entries; parsers/JSON/locks are hand-rolled in-crate on purpose
   (offline-first + supply-chain posture, see SECURITY.md). Adding a
   dependency is an architecture change: raise an ADR first.
2. **Honesty invariants are load-bearing.** Unknowns are journaled,
   never invented; blocked ≠ failed; every report names its evidence.
   Do not "fix" a red acceptance gate by fabricating a value.
3. **Tests move with code.** A behavior change without a test that
   pins it will be reverted by the next phase harness.

## Workflow

1. Make the change in `arf/crates/...` (or docs/templates/fixtures).
2. `cargo test -- --test-threads=1` — all green (126 tests as of
   Phase 9).
3. Run the phase harness(es) whose stage you touched:
   `python3 scripts/validate_phaseN.py`.
4. Update the docs that describe the changed behavior
   (README quickstart, OPERATIONS runbook, TESTING counts).
5. Commit message: one line, imperative, naming the crate/stage
   (e.g. `intake: bound dex marker reads at 64 MiB`).

## Fixture changes

Owned fixtures are built from `tests/fixtures/*-src/` with the pinned
apktool (`research/tools/apktool_3.0.3.jar`); if you change a fixture,
rebuild it and update its ground-truth JSON in the same change.
Never modify a fixture binary by hand.

## Docs changes

`docs/` is the user-facing surface: keep README commands runnable
exactly as written (the phase-9 harness audits this), and keep
ADR-style records for architecture decisions (context / options /
decision / consequences).
