# Phase 9 Report — Reliability and Documentation

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 9 of 9 (final MVP phase, TASKS.md)
**Exit criterion:** *reliability suite green; all mandatory documents complete and current* — **MET**: `validate_phase9.py` ALL PASS; workspace `cargo test` 124/124 green; docs audit checklist green.

---

## 1. What was built

### P9-01 — Crash/resume hardening (crate `arf-reliability::resume`, + `arf resume` CLI)

- **Stage model**: the pipeline is 4 stages with disk markers — intake→`inventory.json`, spec→`spec/spec.json`, generate→`generated/`+`build-report.json`, validate→`coverage-report.json`+`maestro-flows/`.
- **The rule that makes resume safe**: a stage is DONE only when its marker exists **AND parses** (JSON markers); a torn marker from a crash mid-write counts as NOT done and **re-runs**. Stage planning derives from disk truth only — a later marker without an earlier one re-runs from the first hole.
- `arf resume <apk>` prints verified-completed stages + stages-to-run, executes the remainder, and always ends with the cleanup audit. Idempotent: a completed run reports "nothing to do", exit 0.
- Harness simulates crashes at stage boundaries (torn inventory + torn spec markers) and asserts resume completes all artifacts, all parsable.

### P9-02 — Resource-cleanup audit under failure injection (`reliability::cleanup`)

`audit_and_clean` enumerates and reclaims, with every action reported:
- leftover **temp dirs** (`tmp-*` staging copies) — removed;
- **stale lock dirs** (owner pid dead / owner.json unreadable) — reclaimed; **live locks** (pid alive) — kept and reported, never removed;
- **orphaned child processes** of the arf process — killed and reaped, **zombie-aware** (state Z = dead, entry pending reap — not a leak; verified against `/proc/<pid>/stat`).

Failure-injection tests: leaked temp dir removed; stale lock reclaimed + live lock kept; a deliberately leaked `sleep 300` child killed/reaped. Runs at the end of every `resume`.

### P9-03 — Reproducible builds (`reliability::repro`)

- `canonical_report`: recursive JSON re-serialization stripping **documented nondeterminism** (timestamps `generated_at`/`captured_at`, durations, `log_tail`, digests `sha256`, location-embedding keys `project_dir`/`path` — two clean runs live in different dirs by design) and normalizing key order.
- Harness: two clean full-pipeline runs of the fixture → all five reports **digest-identical** after canonicalization (inventory, spec, build-report, coverage-report all "identical"; the apk digest itself is excluded by design and documented — generated APK bytes embed build timestamps).
- Supporting fix: `validate` now back-fills `inventory.json` when a caller skipped straight to validate, making every run dir self-contained (also fixes resume planning when only validate was ever invoked).

### P9-04 — Documentation suite (complete and current)

`docs/`: **README.md** (quickstart mirroring the e2e flow, commands exactly runnable — harness-audited), **ARCHITECTURE.md** (crate map + cross-cutting rules + reliability layer), **SECURITY.md** (5 boundary rules: untrusted APK, subprocess sandboxing, emulator isolation, secrets, dependency hygiene + incident notes), **TESTING.md** (4 tiers, fixture policy, harness map, failure-path tests), **CONTRIBUTING.md** (ground rules incl. the no-dependencies rule), **OPERATIONS.md** (runbook: exit codes incl. blocked≠failed, crash recovery, orchestration notes, troubleshooting), **decisions/adr-001..006** (context/options/decision/consequences), **CHANGELOG.md** (0.1→0.9 per phase). The phase-9 harness audits existence, non-thinness, and required keywords per doc.

## 2. Problems found and fixed during acceptance (honest list)

1. **Spec-stage marker was over-contracted**: it required `static/static-report.json`, which the `validate`/`spec` path never writes (only the standalone `arf static` command does; `run_spec` embeds its own jadx pass). Marker corrected to `spec/spec.json` — the actual stage contract. Discovered because the first harness run failed exactly there.
2. **`validate` never wrote `inventory.json`** — run dirs reached validate-complete without the intake marker (Phase 6-8 run dirs never had it). Fixed by back-filling in `run_validate`; noted as a real self-containment bug the phase surfaced.
3. **Canonicalization gaps**: `captured_at`, `project_dir`, and artifact `path` keys carried run-specific values; the generated APK `sha256` differs run-to-run by design (build timestamps). All documented and stripped by name.
4. **Orphan-audit semantics**: the first harness wrongly expected arf's audit to reap a python-owned sleep (arf reaps **its own** process group only). Harness corrected; the reaping behavior itself is locked by a Rust unit test that injects a real child of the arf process.
5. **Zombie handling in the reaper**: a killed-but-unreaped child keeps its `/proc` entry (zombie). `kill_and_reap` now treats state Z as dead; `child_pids` skips zombies.
6. **Parallel-test interference**: the orphan unit test raced with sibling tests under the default parallel harness (shared `/proc` scanning); made the test own its child exclusively and verified the ppid scan against `/proc` directly.

## 3. Verification

| Check | Result |
|---|---|
| `cargo test -- --test-threads=1` (whole workspace) | **124 passed, 0 failed** (reliability crate: 15) |
| `scripts/validate_phase9.py` | **ALL PASS** (P9-01 torn-marker resume + idempotence; P9-02 audit enumeration; P9-03 identical canonical digests across two clean runs; P9-04 docs audit) |
| Phase 2-8 code untouched except: validate inventory back-fill, resume/cleanup/repro additions, docs | regression-safe by construction; full workspace test green |

## 4. Task status vs TASKS.md Phase 9

| ID | Task | Status |
|---|---|
|---|---|---|
| P9-01 | Crash/resume hardening | **DONE** — kill at any stage boundary, `arf resume` completes the run without trusting corrupted state (torn markers re-run) |
| P9-02 | Resource cleanup audit | **DONE** — failure-injection-tested (temp dirs, stale/live locks, orphaned+ zombie processes); enumerated, nothing leaks |
| P9-03 | Reproducible builds | **DONE** — two clean runs, identical canonical report digests; nondeterminism documented and minimal (clock fields, paths, generated-apk bytes) |
| P9-04 | Docs completion + README | **DONE** — full suite (README/ARCHITECTURE/SECURITY/TESTING/CONTRIBUTING/OPERATIONS/ADR×6/CHANGELOG); audit checklist green |

## 5. Limitations and honest unknowns

1. **Generated APK bytes are not bit-reproducible** (gradle embeds build timestamps) — reported digests are canonicalized; the apk `sha256` is stripped from comparison and the exclusion is documented. True reproducible builds would need `--stacktrace`-style deterministic signing + reproducible-gradle work (backlog).
2. Orphan reaping covers **arf's own process group**; a global system-wide reaper is out of scope (and would be a footgun).
3. Kill-and-resume is verified via **simulated** crashes (torn/partial markers) + real resume runs; live SIGKILL-mid-gradle injection would need a device-timed harness (backlog; the marker mechanism is identical).
4. Docs counts (124 tests) are as of this phase; TESTING.md states the number with its phase tag to stay honest.

## 6. Files

- Crate: `arf/crates/reliability/` — `resume.rs` (7 tests), `cleanup.rs` (4 tests), `repro.rs` (4 tests), `lib.rs` (json_parses)
- CLI: `arf resume` command + validate inventory back-fill (`crates/cli/src/main.rs`)
- Docs: `arf/docs/{README,ARCHITECTURE,SECURITY,TESTING,CONTRIBUTING,OPERATIONS}.md`, `arf/docs/decisions/adr-001..006.md`, `arf/CHANGELOG.md`
- Harness: `scripts/validate_phase9.py`
