# Phase 3 Report — Static Investigation

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 3 of the 9-phase plan (TASKS.md)
**Exit criterion under test:** *evidence-backed static report for the fixture:
screens' backing classes, navigation structure, coverage and unknowns* — **met**,
see §3.

---

## 1. What was built

**`crates/static-analysis`** (new, std-only like the rest of the workspace):

| Module | Contents |
|---|---|
| `jadx.rs` (P3-01) | Digest-pinned jadx 1.5.7 runner: SHA-256 of `jadx-1.5.7-all.jar` verified before every invocation (`31d8d8ad…`); bounded wait (poll-loop + kill on deadline); typed outcomes — `Decompiled{java_files, error_count, warn_count, duration, log_tail}`, `NoCode`, `ToolMissing`, `TimedOut`, `Failed` |
| `sources.rs` (P3-02) | Line-oriented defensive parser of decompiled `.java`: package/class/superclass (any modifiers), fields, method names, `static final String` route constants, `new Intent(this, X.class)` targets, `putExtra`/`getStringExtra` keys, imports/referenced types, Compose markers, JADX WARN/ERROR notices. Also aggregate views: `activities()`, `data_layer()`, `route_constants()`, `transitions()` |
| `report.rs` (P3-03) | `StaticReport` + **severity-graded unknowns ledger**: `blocking` (no dex / classes unreachable), `degraded` (jadx per-method errors, scan/dex class-count gaps), `info` (unresolved resource refs, runtime not observed). `worst_severity()` drives CLI exit policy (blocking → exit 3, distinct from tool failure exit 1) |

**CLI:** `arf static <apk>` — intake (Phase 2 reuse) → jadx (bounded, pinned) →
source scan → `static/static-report.json` + 2 evidence records
(`static-sources`, `static-report`) with payload SHA-256 in `evidence_refs`
(schema-conformant `evidenceRef`).

**Real-dex fixture** (`tests/fixtures/arf-notes-real.apk` + `real-expected.json`
ground truth): hand-written smali (MainActivity with `ROUTE_DETAIL="notes/detail"`
navigation constant + `Intent(this, NoteDetailActivity.class)` + `putExtra("note_id")`,
NoteDetailActivity reading the extra, `data/Note` model, `data/NoteRepository`
with `loadNotes/loadNote/saveNote/deleteNote`), assembled by apktool 3.0.3
baksmali into a real classes.dex — **decompiles with zero jadx errors**.

**New schema:** `schemas/static-report.schema.json` (Draft 2020-12, `$ref`
into `common.json`, graded-unknown `$defs`, minItems 1 on unknowns — silent
success is structurally impossible at the schema level).

## 2. Verification performed (all rerun and passing)

| Check | Command | Result |
|---|---|---|
| Unit tests (parser fixtures, severity ordering, report JSON, unknowns assembly) | `cargo test -p arf-static-analysis` | 11 passed |
| Integration e2e: real fixture full extraction (4/4 classes, routes, transitions, data layer, ratio 1.0, no degraded/blocking unknowns) | `cargo test --test phase3_e2e` | 4 passed |
| Whole workspace regression | `cargo test` | 39 passed, 0 failed |
| Schema + ground truth + evidence validation | `python3 scripts/validate_phase3.py` | **ALL PASS** |
| Phase 2 regression (intake/evidence unchanged) | `python3 scripts/validate_phase2.py` | ALL PASS |

### Ground-truth cross-check (real fixture, from `real-expected.json`)

Every hand-written fact was recovered from the decompiled output: superclasses
(`Activity`, `Object` — jadx emits simple names/omits Object default, matching
normalized), methods (`onCreate`, `openDetail`, `loadNotes`, `loadNote`,
`saveNote`, `deleteNote`, constructors), route constant
`ROUTE_DETAIL = "notes/detail"`, intent transition MainActivity →
NoteDetailActivity with `note_id` extra written and read, data-layer classes
`Note` (fields id:int, title:String, body:String) and `NoteRepository`.

### Unknowns ledger behavior (P3-03)

- `arf-notes-fixture.apk` (no dex): **exit 3**, `no_dex` unknown at **blocking**
- `arf-notes-kotlin-compose.apk` (synthetic marker dex): jadx errors recorded as
  `jadx_method_errors` **degraded** unknown; report still emitted; clean-success
  fabrication is impossible (schema `minItems 1` on unknowns + severity policy)
- Clean fixture still honestly records **info** unknowns: resource refs
  unresolved, runtime behavior not observed

## 3. Exit-criteria demonstration

```
$ arf static tests/fixtures/arf-notes-real.apk --run-dir /tmp/arf-static-real
run_id:            run-f7878979-170d-f67c-2063-a5eae87a5e40
stage:             STATIC_ANALYSIS
dex_classes:       4     decompiled: 4     jadx_errors: 0
decompile_ratio:   1.000
report:            /tmp/arf-static-real/static/static-report.json
status:            succeeded
```

Report validates against `static-report.schema.json`; evidence records validate
against `evidence.schema.json`; payload digests verified.

## 4. Task status vs TASKS.md Phase 3

| ID | Task | Status | Notes |
|---|---|---|---|
| P3-01 | integrations/jadx | **DONE** | digest-pinned runner, bounded, coverage recorded (`decompile_ratio`), error capture in report + logs |
| P3-02 | crates/static-analysis | **DONE** | class/resource/navigation analysis with evidence refs; activities + navigation graph + data-layer classes extracted for the real fixture |
| P3-03 | Unknowns ledger | **DONE** | severity-graded; no-dex → blocking (exit 3); partial decompile → degraded; never silent (schema enforces `minItems: 1`) |

## 5. Limitations and honest unknowns

1. **Source extraction is line-oriented** on jadx's output shape: exotic
   decompiler artifacts (nested generics in class decls, annotation lines
   before fields) are skipped rather than parsed; skipped lines are not
   individually flagged (info-level note covers the general risk).
2. **jadx emits simple superclass names** (`Activity` not
   `android.app.Activity`) — the validation harness normalizes; the report
   stores what jadx emitted (traceable to source evidence).
3. **`count_dex_classes` returns `None`** (dex header parse not implemented);
   coverage uses decompiled count in that case; the classes_missing gap check
   activates only when a count is available. Recorded here as a known cut.
4. **Compose/Room-style apps** are not exercised by the real fixture (sandbox
   has no Android SDK to compile Kotlin); Compose markers are detected from dex
   strings (Phase 2) but Compose *screen tree* extraction is Phase 4+ work.
5. jadx `--output-format json` exists but was not needed: java-text parsing
   gives us class-level facts with clearer provenance; JSON mode remains an
   option for later phases.

## 6. Files

- Code: `arf/crates/static-analysis` (jadx.rs, sources.rs, report.rs) + `arf CLI static` command
- Fixture: `arf/tests/fixtures/arf-notes-real.apk` + `real-expected.json` + `real-src/` smali
- Schema: `download/android-recreation-factory/schemas/static-report.schema.json`
- Harness: `scripts/validate_phase3.py`
- This report: `arf/docs/reports/phase3-report.md`
