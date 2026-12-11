# Phase 5 Report — Evidence-backed Specifications

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 5 of the 9-phase plan (TASKS.md)
**Exit criterion:** *machine-readable spec for the fixture, human-reviewable, with per-element provenance* — **MET**: `arf spec` produces a spec.schema.json-valid document with 3 screens, 2 workflows, 4 features, 2 data entities, every element carrying evidence refs verified byte-for-byte on disk, plus a human-reviewable text summary.

---

## 1. What was built

### P5-01 `crates/workflow-discovery`

| Piece | Detail |
|---|---|
| `nav_edges` | Edges built with **method-level attribution**: each `new Intent(this, X.class)` call site inside method M of class A yields edge `A --M--> X` (parser upgrade in static-analysis records `(method, target)` pairs). Trigger names are now exact, not best-effort. |
| `discover` | Screen inventory (activities → `scr-*` records with status/confidence/entry+exit triggers), workflow graphs (maximal simple paths over nav edges, depth ≤ 4), runtime promotion (a Phase 4-captured activity flips its screen to `captured_runtime`/confidence 1.0). |
| Honesty model | Every screen carries the unknown "runtime layout and element list not observed (no device capture)"; screens without any nav edges are flagged; jadx-error classes are flagged. |

### P5-02 `crates/specification` + `spec.schema.json`

- **Schema** (`schemas/spec.schema.json`, Draft 2020-12, refs common/screen/feature): apk block (sha256/package/label/min_sdk/permissions), framework block (primary + confidence + signals), screens (embedded screen.schema.json records), features (feature.schema.json records), workflows (steps with per-step evidence), data_contract (entities with fields/operations/evidence), unknowns (reason_code + severity + source_stage), evidence_refs.
- **Assembler** `assemble_spec`: propagates upstream unknowns from the static report with severity preserved; Phase 4 runtime block propagates as a **blocking** unknown (`runtime_blocked_no_device`); when Phase 4 simply didn't run (this sandbox), a **degraded** `runtime_not_run` unknown is carried; framework honesty preserved (`primary: "unknown", confidence: 0.00` — no invented framework).
- Features synthesized two ways: ui_flow per workflow (steps carry the workflow's evidence) and data_management per data-layer class (operations from decompiled methods, unknown: persistence backend not established).

### CLI `arf spec <apk>`

Runs intake → framework re-detect → jadx (reuses existing jadx-out) → scan → per-class evidence payloads (each decompiled source file is an evidence record) → reads `explore/screens.json` when the runtime stage ran (runtime screen promotion) or `explore-blocked.json` (blocked propagation) → assembles spec.json + spec-document evidence record + human summary.

## 2. Fixture evolution (honest, versioned)

The Phase 5 acceptance criterion requires **≥3 screens and ≥2 workflows**; the real-dex fixture had 2 activities and 1 nav edge. We extended the fixture *itself* (not fabricated data — the new APK genuinely contains the new code):

- `AboutActivity` added (smali, apktool 3.0.3 build): onCreate + reads `version` extra.
- Navigation edges added: `MainActivity --openAbout--> AboutActivity`, `NoteDetailActivity --openAbout--> AboutActivity` (each method writes the `version` extra; AboutActivity reads it).
- Manifest declares the third activity.
- Ground truth (`real-expected.json`) updated in lockstep: 5 classes, 3 activities, 3 intent transitions, `version` extras.
- A first draft put a self-referencing `openAbout` in AboutActivity itself; that produced a meaningless self-loop edge and was **removed** (fixture rebuilt) — final navigation graph is clean.

## 3. Verification (all rerun and passing)

| Check | Result |
|---|---|
| `cargo test` (whole workspace) | **66 passed, 0 failed** |
| `python3 scripts/validate_phase5.py` | **ALL PASS** |
| Phase 2 / 3 / 4 harness regression | ALL PASS ×3 |

Harness detail: spec validates against spec.schema.json **and** every embedded screen/feature validates against its own schema; ≥3 screens and ≥2 workflows with evidence-linked nodes (P5-01 acceptance); every screen/workflow/feature/entity evidence ref resolves to an on-disk payload whose sha256 matches byte-for-byte; honesty asserts all screens `inferred_static` with confidence < 1 (no device → no invented runtime facts) and the runtime-gap unknown at degraded-or-blocking severity; ground truth cross-check (all screens + all 3 nav edges present in spec navigation); human-reviewable summary rendered (every screen and workflow named).

Mid-run defects caught and fixed by the harness/tests themselves:
1. Main→Detail edge was labeled trigger `openAbout` (class-level best-effort attribution) — fixed with method-level Intent call-site attribution in the parser + `method_transitions()`.
2. `AboutActivity → AboutActivity` self-loop from the first fixture draft — removed at the fixture level.
3. Phase 4's fake-adb test hit a `Text file busy` race between parallel tests sharing one script path — fixed with per-call unique dirs (atomic seq counter).

## 4. Task status vs TASKS.md Phase 5

| ID | Task | Status | Notes |
|---|---|---|---|
| P5-01 | crates/workflow-discovery | **DONE** | Fixture yields 3 screens + 2 workflows with evidence-linked nodes (acceptance met: ≥3/≥2) |
| P5-02 | crates/specification | **DONE** | Spec validates against schemas; every element carries evidence refs; unobserved behaviors (runtime layout, persistence backend, framework) appear as unknowns |

## 5. Limitations and honest unknowns

1. **Screens are `inferred_static`** — Phase 4 is environment-blocked (no device), so no screenshots/element lists exist; spec marks this at degraded severity (`runtime_not_run`) and the blocked variant propagates blocking severity when `explore-blocked.json` is present in the run dir. Layout/content specifics remain unknown until a device run.
2. Trigger attribution is now method-exact for Intent-based navigation, but the **UI element** that invokes the method (which button) is unknown without runtime capture — carried as the screen-level unknown.
3. Workflow enumeration covers Intent navigation only; fragment-based or Compose-navigation flows are out of scope for this fixture (it has none — verified from the manifest + scan).
4. Framework verdict is honestly `unknown` (plain `android.app.Activity`, no markers) with 0.00 confidence.
5. `min_sdk` in the spec comes from the manifest when present (fixture: 24).

## 6. Files

- Code: `arf/crates/workflow-discovery`, `arf/crates/specification`, `arf spec` CLI; parser upgrade in `crates/static-analysis/src/sources.rs` (method-level Intent attribution)
- Schema: `download/android-recreation-factory/schemas/spec.schema.json`
- Fixture: rebuilt `arf-notes-real.apk` + updated `real-expected.json` (+ real-src smali/manifest)
- Harness: `scripts/validate_phase5.py`
- This report: `arf/docs/reports/phase5-report.md`
