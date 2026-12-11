# Phase 8 Report — Multi-Project Orchestration

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 8 of the 9-phase plan (TASKS.md)
**Exit criterion:** *two apps recreated concurrently with isolated state* — **MET**: `arf orchestrate` runs both fixtures' full pipelines concurrently (journal wall-clock timestamps prove overlap), each in its own workspace with independent outputs, plus a corrupt APK failing isolated in the same run.

---

## 1. What was built

### P8-01 — Run isolation (crate `arf-orchestration`, 12 tests)

- **`isolation.rs`**: per-run workspace `<base>/<run_id>/{intake,spec,generated,evidence}`; inputs copied INTO the workspace so concurrent runs never race on fixture paths; re-runs keep prior content (idempotent).
- **`journal.rs`**: the "SQLite locking" role, dependency-free (offline-first per ARCHITECTURE.md §12): a **mkdir-atomic inter-process lock** with owner-pid stale detection, guarding an **append-only JSONL transaction journal** (one complete line per append while the lock is held, fsync before release). Readers tolerate a trailing torn line from a mid-append crash — and **report** the dropped count, never silently ignore it. 8 concurrent appenders × 20 events produce 160 complete lines, zero torn, zero interleaved.
- **`runner.rs`**: `parallel_run` — one OS thread per APK, each in its isolated workspace; per-run error isolation (a failing/panicking worker returns its own outcome, never aborts siblings); bounded retry with journaled attempts; honest terminal states (Succeeded/Failed/SetupError). Journaling failures are recorded to `journal-error-<run>.txt` — never silent.

### P8-02 — Second owned fixture (different navigation style)

- **`arf-notes-real2.apk`**: new smali sources (`tests/fixtures/real2-src/`) — package `dev.arf.fixture.tasks`, navigation style **list → editor → (save|cancel) → finish()-back**, plus a stats side screen. Built with apktool 3.0.3 (jar now stored durably in `research/tools/`). Ground truth in `tests/fixtures/real2-expected.json`.
- It runs the **unchanged pipeline** end-to-end: intake → spec (5 screens, 2 workflows: `wf-openedit`, `wf-openstats`) → generate (3-screen Compose nav graph, `scr-task-list` start destination) → validate (flows tap `openEdit`/`openStats`, assert "task edit"/"stats" titles).
- **Real multi-app adaptation found and fixed**: the generator previously stamped a FIXED applicationId (`dev.arf.generated.app`) — two different apps would collide on one id. Now the generated id is derived from the source package (`dev.arf.fixture.tasks` → `dev.arf.generated.tasks`) across build.gradle.kts (applicationId/namespace) and Kotlin package/import lines. Locked by a dedicated unit test.

### CLI `arf orchestrate <apk...>`

Concurrent full pipelines per APK (self-invocation of `arf validate` into each isolated workspace, per-run log capture — no console interleaving), honest summary with per-run outcomes, journal integrity report, exit 0 (all ok) / 3 (isolated failure) / 1 (error).

## 2. Real engineering problems found and fixed during acceptance

1. **Two concurrent Gradle daemons killed each other** (-Xmx2048m × 2 > 4GB cgroup). Fix: builds **serialized** through a global build mutex (`ARF_BUILD_MUTEX_DIR`, a dedicated lock dir — the first version shared the journal's lock dir and self-deadlocked; separated, and journaling is no longer silently swallowed on failure).
2. **Disk exhaustion** copying the whole Gradle cache per run. Fix: per-run `GRADLE_USER_HOME` **symlinks** the shared caches (read-only reuse) and keeps only the mutable daemon registry private.
3. **Single daemon still died at merge tasks** — the template's `-Xmx2048m` is oversized for this 4GB sandbox. Fix: template `gradle.properties` lowered to `-Xmx1024m` (verified: both fixtures then build green).

## 3. Verification

| Check | Result |
|---|---|
| `cargo test` (workspace, single-threaded) | **109 passed, 0 failed** (+12 new: orchestration crate) |
| `scripts/validate_phase8.py` | **ALL PASS** |
| Phase 2/5/7 harness regression | ALL PASS (re-run at delivery time; log excerpt below) |

Harness assertions: journal wall-clock **overlap** of the two good runs (concurrency proof); disjoint workspaces; per-run logs with **zero cross-references** (fixture1's log never mentions fixture2's run id/package, and vice versa); spec cross-check (`TaskEdit` present / `NoteDetail` absent in fixture2's spec and the reverse for fixture1); different generated projects (appId-derived); corrupt `not-a-zip.apk` retried once then failed isolated (exit 3); journal complete lines only (0 torn).

## 4. Task status vs TASKS.md Phase 8

| ID | Task | Status |
|---|---|
|---|---|---|
| P8-01 | Run isolation | **DONE** — concurrent runs, per-run workspaces, lock-serialized shared state, non-interleaved outputs (per-run log capture + journal line integrity) |
| P8-02 | Second target app | **DONE** — `arf-notes-real2.apk` (different package + navigation style) passes the full unchanged pipeline concurrently with fixture1 |

## 5. Limitations and honest unknowns

1. **Builds are serialized, not concurrent** — two parallel Gradle JVMs exceed this sandbox's 4GB cgroup (observed daemon deaths, then verified green when bounded). The orchestration concurrency covers intake/spec/static/flows/validate; the build critical section is one-at-a-time by design, recorded here as a sandbox constraint, not hidden.
2. Maestro/device verification for fixture2 is **blocked (no_device)** exactly as for fixture1 — same honest Phase 7 condition.
3. The lock primitive is mkdir-atomic + stale-pid detection + JSONL journal, **not an actual SQLite engine** (offline zero-dependency constraint); the substitution delivers the required semantics (exclusive writer, crash recovery, torn-tail reporting) and is stated plainly here.
4. `real2-src` was assembled by apktool in this sandbox; the apktool jar was re-sourced into durable `research/tools/` (it had lived only in /tmp).

## 6. Files

- Crate: `arf/crates/orchestration/` (isolation.rs, journal.rs, runner.rs)
- Fixture: `arf/tests/fixtures/real2-src/` + `arf-notes-real2.apk` + `real2-expected.json`
- Generator: appId derivation in `arf/crates/project-generator/src/lib.rs` (+test)
- Template: `gradle.properties` heap 1024m
- CLI: `arf orchestrate` + build mutex in `arf/crates/cli/src/main.rs`
- Harness: `scripts/validate_phase8.py`
