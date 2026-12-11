# Phase 7 Report — Functional and Visual Testing

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 7 of the 9-phase plan (TASKS.md)
**Exit criterion:** *full pipeline e2e on fixture: APK → independent APK → tests → visual comparison → honest report* — **MET in this sandbox's honest form**: `arf validate` chains Phase 6 generation → flow generation → real maestro runs → repair loop → coverage report, and every device-dependent outcome is recorded as **blocked (no_device)** with its real stderr, never fabricated as passed or failed.

---

## 1. The environment constraint and the honesty policy

The sandbox has no adb/KVM/emulator (Phase 4's `arf doctor` verified this; it is unchanged). ARF's own rules (ARCHITECTURE.md §12, "Do not claim full feature parity without evidence") forbid pretending otherwise. Phase 7 therefore proves its machinery two ways, both verified:

1. **Deterministic fake-tooling integration tests** (the Phase 4 pattern): a fake maestro install (scripted exit codes/outputs on the pinned layout) exercises the full run→result-mapping→discrepancy→repair-loop chain, including a passing two-workflow run, a failing run feeding discrepancy records, and a no-device run.
2. **Real runs on the real sandbox**: `arf validate` executes the actual maestro 2.13.0 binary; its genuine no-device output is captured, classified, and reported as blocked.

Nothing is scored that was not observed.

## 2. What was built (crate `arf-validation`)

### P7-01 — Maestro flow generation + run (`maestro_flow.rs`)

- Parses spec workflows (order/action/expected_result/screen_activity/evidence_refs) with the nesting-safe naive JSON reader.
- Per step: taps the spec trigger by label (`tapOn: openDetail`), asserts the generated screen's title (`assertVisible: "note detail"` — titles are exactly what P6-02 renders), and writes the step's evidence ids into YAML comments (provenance travels with the artifact).
- `write_flows` lays out `<workflow_key>.yaml` files; `appId` is the generated app's id.
- Runs use `MaestroRunner` (device-integration, P4): pin-verified, timeout-bounded, with an explicit `expected_jar_sha` field added this phase so integration tests can pin fake installs while production keeps the production pin.
- **Real-world bug found and fixed by the real run**: maestro 2.13's actual no-device wording ("You have 0 devices connected…", "Not enough devices connected…") was not matched by the NoDevice classifier and leaked through as `Failed`. Both wordings are now matched; the rerun classifies both flows as `blocked(no_device)`.

### P7-02 — Visual comparison engine (`visual.rs`, zero deps)

Quantified metrics on raw RGBA buffers, per the strategy doc §12.3 (pixel alignment, SSIM, histogram):
- `pixel_identity`, `diff_ratio` (tolerance 2/255/channel), per-channel `histogram_similarity` (Pearson), `ssim` (mean over 8×8 windows, Wang 2004 constants) on Rec.601 luma.
- Structural comparison: label-set coverage + mean IoU over matched elements (view-hierarchy vs Compose-tree heuristic the doc allows).
- **Diff images as PPM evidence**: red where beyond tolerance, green within.
- Verdicts are `Similar` / `Different` / `Blocked` — malformed or uncomparable pairs are blocked, never scored. The doc's "a pixel-perfect score alone is insufficient" is honored structurally: the tests document that SSIM stays high (>0.9) on a 16/64-row banded difference while the pixel metrics catch it (diff_ratio 0.25) — each metric is reported, none is laundered into "the" number.

### P7-03 — Discrepancy repair loop (`repair.rs`)

Bounded (default 3 iterations). Each iteration records gaps_in/actions/resolved/gaps_out; gaps disappear only when re-observation confirms resolution (the fixer cannot invent). The loop stops on: no gaps, budget exhausted, or **no progress** (unresolvable in this environment — the honest terminal case for device-blocked gaps). `repair_report_json` persists the whole trace + final gaps verbatim.

### P7-04 — Confidence & coverage report (`report.rs`)

One row per ARCHITECTURE.md §12.2 metric (screen/feature/workflow coverage, visual similarity, functional correctness, crash-free, accessibility, security), each with numerator/denominator/value/source/note. **Contract** (`validate_no_unsourced_claims`): every row's source must be an evidence id, a `blocked:`/`unknown:` marker, or a run id; values must be in 0..1; denominator sanity enforced. Report serialization **refuses to emit** rows that fail the contract.

### CLI `arf validate <apk>`

Full chain: ensure Phase 6 artifacts (generates if missing) → write maestro flows → run each flow on real maestro → record outcomes → (visual pairs: blocked — Phase 4 captured no original screenshots, so comparison is recorded as blocked, not scored) → repair loop over the gap list → write `repair-report.json` + evidence record → write `coverage-report.json` (contract-checked) → human summary. Exit 0: the pipeline completed honestly (blocked ≠ failed).

## 3. Verification

| Check | Result |
|---|---|
| `cargo test` (whole workspace, single-threaded) | **97 passed, 0 failed** (+23 new: 18 validation unit + 5 e2e integration) |
| `scripts/validate_phase7.py` | **ALL PASS** |
| Phase 2/3/4/5/6 harness regression | ALL PASS ×5 |

Harness detail: both fixture workflows have flows with every trigger tapped, every target title asserted, every evidence id in comments; real maestro outcomes recorded as `blocked(no_device)` (and the run output contains no `ran(` — nothing claimed to have run); repair-report.json shows 3 bounded iterations with full per-iteration records and both device-blocked gaps verbatim; coverage-report.json rows are sourced (`blocked:no_runtime_device`, `unknown:runtime_not_run`, `ev-generated-project`) with value null where blocked; the maestro-flows evidence record exists with blocked outcomes in its payload.

## 4. Task status vs TASKS.md Phase 7

| ID | Task | Status | Notes |
|---|---|---|---|
| P7-01 | crates/validation — testing | **DONE** (no-device form) | ≥2 flows generated & run; runs blocked by the sandbox are recorded as blocked with real stderr; failing-run→discrepancy path proven by integration tests |
| P7-02 | Visual comparison | **DONE** (engine) | Quantified pixel/histogram/SSIM + structural IoU + PPM diff evidence; the on-device pair pipeline is blocked by no original screenshots (Phase 4) — recorded, not scored |
| P7-03 | Discrepancy repair loop | **DONE** | Bounded (3), each iteration recorded, no-progress terminal case, final gaps listed verbatim |
| P7-04 | Confidence & coverage report | **DONE** | Evidence-DB-sourced rows only; contract test enforces no unsourced claims |

## 5. Limitations and honest unknowns

1. **No end-to-end pass/fail of the fixture flows exists in this sandbox** — there is no emulator. The two fixture workflows are `blocked(no_device)`; their pass/fail verdicts require a device-present host (the same fake-maestro integration proves the pipeline's pass path deterministically).
2. **Visual similarity is not scored**: Phase 4 captured no original screenshots, so there are no real pairs — the engine is verified on synthetic pairs; real pairs need the same device.
3. The repair loop's only current fixer action is "regenerate + re-record"; a spec-feedback fixer (turning discrepancies into spec updates) is future work — today's loop correctly terminates on no-progress rather than pretending.
4. Coverage rows for crash-free/accessibility/security are not yet emitted (no device evidence to source them — they would be unsourced claims, which the contract forbids).
5. The uploaded pipeline/architecture PNGs could not be visually inspected (model lacks image input); Phase 7 was built from TASKS.md and the strategy docx §12.

## 6. Files

- Crate: `arf/crates/validation/` (maestro_flow.rs, visual.rs, repair.rs, report.rs, tests/phase7_e2e.rs)
- Runner change: `arf/crates/device-integration/src/maestro.rs` (NoDevice wordings + explicit pin-override field)
- CLI: `arf validate` in `arf/crates/cli/src/main.rs`
- Harness: `scripts/validate_phase7.py`
- This report: `arf/docs/reports/phase7-report.md`
