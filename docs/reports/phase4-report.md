# Phase 4 Report — Emulator Exploration

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 4 of the 9-phase plan (TASKS.md)
**Exit criterion:** *fixture app explored on emulator; screens/workflows captured with evidence; no fake data when device unavailable (stage blocks, resumes)* — **met in the exact form TASKS.md specifies for a no-device sandbox**: the stage blocks honestly with a blocking unknown and recorded evidence; the device-present capture chain is fully implemented and exercised deterministically (fake-adb integration test + harness), with outputs labeled as such. No screens were fabricated.

---

## 1. Environment findings (recorded, per P4-01)

`arf doctor` probes every runtime requirement and reports versions/digests:

| Capability | Status (this sandbox) | Detail |
|---|---|---|
| adb | **missing** | platform-tools not on PATH |
| adb-devices | **missing** | no device attached (adb itself absent) |
| kvm | **missing** | `/dev/kvm` absent — emulator cannot run accelerated |
| android-sdk | **missing** | no ANDROID_HOME / emulator binary |
| maestro | ok | 2.13.0, jar digest `275c4724f54b2af2…` pinned |
| jadx | ok | 1.5.7, jar digest `31d8d8add65e5c7f…` pinned |
| java | ok | OpenJDK 21.0.13.1 |

`runtime_capture_possible: false` — therefore **no emulator run happened in this sandbox and none was claimed**. (Side note: the maestro 2.13.0 install under `research/tools` was broken — 77 jars missing including log4j-core; restored from the complete `/tmp` copy, then pinned and verified.)

## 2. What was built

**`crates/device-integration`** (new, std-only):

| Module | Contents |
|---|---|
| `doctor.rs` (P4-01) | Capability probe: adb (version + attached-device check), `/dev/kvm`, Android SDK dirs, maestro + jadx (digest pins from the tool lock), java. `EnvironmentReport::runtime_capture_possible()` drives the explore decision. JSON report for evidence. |
| `adb.rs` (P4-02) | `AdbRunner`: bounded waits (poll + kill), captured stderr, typed `AdbError` (`AdbMissing`/`DeviceNotTargeted`/`CommandFailed`/`TimedOut`). Device-touching commands **require** a bound serial (`-s`); unbound runners refuse them (P4-04). Operations: `install`, `launch` (am start -n), `reset_app_state` (pm clear), `dump_ui` (uiautomator + pull), `screencap` (+ pull), `current_activity` (dumpsys topResumedActivity parse). |
| `isolation.rs` (P4-04) | `IsolationRules` — network **off** by default, app state reset between runs (`pm clear`), explicit-targeting validation. |
| `explore.rs` (P4-02/03) | `explore_on_device`: pre-run isolation → per-activity (am start → dumpsys → screencap+pull, uiautomator dump+pull) → `ScreenCapture` list. `traversal_plan` derives the hop list from the static stage's activities. No-device path: `blocked(reasons)`. |
| `maestro.rs` (P4-03) | Digest-pinned maestro 2.13.0 wrapper; `MAESTRO_CLI_NO_ANALYTICS=1` enforced by the wrapper env; flow runner with bounded wait; `NoDevice`/`Failed`/`Ran` outcomes. |

**CLI:** `arf doctor` (environment report, always exit 0 — missing capability is a finding, not a tool failure) and `arf explore <apk>`:
- **Device present** → install → isolate (`pm clear`, network-off assertion) → per-activity capture → `explore/screens.json` (screen.schema.json-shaped records with real evidence ids + payload digests) + evidence records (`screen-*-shot`, `screen-*-uitree`) + doctor-report evidence.
- **No device (this sandbox)** → `explore/explore-blocked.json` with reasons, a **blocking** unknown (`no_runtime_device`), evidence records for doctor-report + the block itself, `screens.json` **never written** — exit 4 (distinct: 0 ok / 1 tool-fail / 3 static-block / 4 env-block).

## 3. Verification performed (all rerun and passing)

| Check | Command | Result |
|---|---|---|
| Unit tests (doctor honesty, adb targeting refusal, isolation defaults, maestro pin) | `cargo test -p arf-device-integration --lib` | 12 passed, 1 ignored (real-device e2e) |
| Integration: fake-adb full chain + honest-sandbox assertions | `cargo test --test phase4_e2e` | 6 passed |
| Whole workspace regression | `cargo test` | **58 passed, 0 failed** |
| Phase 4 harness (both paths: honest block + fake-device chain) | `python3 scripts/validate_phase4.py` | **ALL PASS** |
| Phase 2 / Phase 3 regression | `validate_phase2.py` / `validate_phase3.py` | ALL PASS / ALL PASS |

Harness detail (A): doctor reports adb/kvm/sdk **missing** in this sandbox, maestro pinned `275c4724…`, `runtime_capture_possible: false`; explore exits **4**; blocked record carries the blocking unknown; **screens.json absent — zero fabricated screens** (explicitly asserted). (B): with a fake adb on PATH, the full chain runs and screens.json contains ≥2 schema-valid screen records whose evidence ids are real, with payload digests verified byte-for-byte.

The maestro no-device behavior was verified **live** (not simulated): running an actual flow YAML through the pinned CLI in this sandbox yields the no-device outcome, asserted in `maestro_pin_and_no_device_flow`.

## 4. Task status vs TASKS.md Phase 4

| ID | Task | Status | Notes |
|---|---|---|---|
| P4-01 | Runtime env spec + provisioning | **DONE** | `arf doctor` reports each requirement with versions/digests; Phase 4 env absence recorded ("sandbox had no KVM/adb") exactly as the acceptance criterion asked |
| P4-02 | integrations/adb | **DONE** (code + deterministic verification) | Device harness implemented (install/launch/dump/screencap/traversal); in-sandbox capture impossible → blocked; chain verified via fake-adb integration test, outputs labeled as fake-device runs |
| P4-03 | integrations/maestro | **DONE** | Pinned 2.13.0, `MAESTRO_CLI_NO_ANALYTICS=1`, flow runner + result capture; no-device run recorded honestly (live-verified) |
| P4-04 | Isolation rules | **DONE** | Network-off default, `pm clear` reset per run, explicit `-s` targeting enforced — asserted in unit + integration tests |

## 5. Limitations and honest unknowns

1. **No emulator run occurred** — none was possible and none was faked. Runtime screen evidence for the real fixture does not exist yet; the stage resumes when a device/emulator backend exists (run `arf doctor` to re-check).
2. The device-present path was verified with a **fake adb** (scripted subcommands). It proves our pipeline's logic — argument shapes, parsing, artifact handling, schema/evidence flow — not real Android behavior. This is a declared test double, clearly labeled in the harness output, not presented as device evidence.
3. `uiautomator dump`'s remote path handling assumes `/sdcard` is writable (standard); some system images restrict it — would surface as `CommandFailed` there, recorded as unknown.
4. Maestro flow generation (YAML) is minimal (`launchApp`); richer flows belong to Phase 5 workflow specs.
5. `current_activity` parses `mResumedActivity`/`topResumedActivity`; older Android versions (≤ 9) only have `mResumedActivity` — handled; exotic OEM dumpsys formats would yield an empty activity string (honest gap).

## 6. Files

- Code: `arf/crates/device-integration` (doctor.rs, adb.rs, isolation.rs, explore.rs, maestro.rs) + `arf doctor` / `arf explore` CLI
- Tests: `crates/device-integration/tests/phase4_e2e.rs` (+12 unit tests)
- Harness: `scripts/validate_phase4.py`
- This report: `arf/docs/reports/phase4-report.md`
