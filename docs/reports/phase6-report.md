# Phase 6 Report — Single-app Kotlin + Compose Generation

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-10
**Stage:** Phase 6 of the 9-phase plan (TASKS.md)
**Exit criterion:** *`arf recreate <fixture.apk>` produces a buildable independent Kotlin+Compose project + APK* — **MET**: `arf generate` turns the Phase 5 spec into a 16-file Kotlin + Jetpack Compose Gradle project that really builds under Gradle 8.7 / AGP 8.5.2 / Kotlin 2.0.21 and produces a 9.8 MB `app-debug.apk` with its sha256 recorded and verified byte-for-byte in `build-report.json`.

---

## 1. Environment provisioning (the "Phase 6 host")

The sandbox initially had none of the Android build stack. Installed under `research/android-env/` during this phase (all network downloads, verified):

| Tool | Version | Source | Verification |
|---|---|---|---|
| Android SDK | platforms;android-34, build-tools;34.0.0, platform-tools | dl.google.com cmdline-tools | sdkmanager install exit 0 |
| Gradle | 8.7 | services.gradle.org | `gradle --version` |
| kotlinc | 2.0.21 (JVM) | JetBrains GitHub release | compiles a test file |
| maestro | 2.13.0 | GitHub release (restored after an environment reset clobbered it) | `--version` prints 2.13.0 |

Maven Central rate-limited this sandbox's IP (HTTP 429) mid-phase. Resolution: the template's `settings.gradle.kts` gained a supplemental mirror repository (Aliyun) listed **after** the standard `google()` + `mavenCentral()`; standard repos stay canonical and the build is unchanged where Maven Central is healthy. A shared `GRADLE_USER_HOME` (env `ARF_GRADLE_HOME`) keeps the dependency cache warm across runs.

## 2. What was built

### P6-01 `templates/android-kotlin-compose`

Single-module Gradle template: pinned version catalog (`gradle/libs.versions.toml`: AGP 8.5.2, Kotlin 2.0.21, Compose BOM 2024.10.01, navigation-compose 2.8.4), Compose-compiler plugin, `gradle.properties` with `android.useAndroidX`, Material theme, GitHub Actions CI (temurin 21 + assembleDebug + artifact upload). **Acceptance met**: builds standalone with zero warnings and produces a debug APK (verified; 9.8 MB; zero `warning` lines under `--warning-mode all`).

### P6-02 `crates/project-generator`

- **Spec → code, spec is the single source of truth.** Naive-but-tested JSON reader (`parse_spec`) pulls screens/navigation/data_contract/permissions/unknowns; nothing is invented beyond the spec.
- Screens: one `@Composable` file per spec screen (`MainScreen`/`NoteDetailScreen`/`AboutScreen`), titles from activity names, incoming nav args as parameters.
- Navigation: Navigation-Compose `NavHost` with one route per `screen_key`, query parameters from spec extras (`note_id`), `navArgument` declarations, trigger-named `navigateXxxViaTrigger` helpers (deduplicated), start destination = the screen with no incoming edges (honest choice, recorded in the decisions ledger).
- Data layer: `data class Note` + `object NoteRepository` from `data_contract` (fields typed via a mapping from spec types; operations with minimal inferred signatures). **Room/WorkManager only when the spec demands them — the fixture spec explicitly carries the unknown "persistence backend not observed", so none was generated** (decision recorded; in-memory instead).
- Provenance: every generated Kotlin file carries a header with `run_id`, `apk_sha256`, element evidence ids and carried unknowns; `README.md` in the generated project lists spec provenance + the full honest-unknown list.
- Decisions ledger: 6 entries (module layout, Compose default, nav graph, in-memory data, no-Room, start destination), each with its spec basis.
- 5 unit tests: parse, generate, **clean-room** (no jadx artifacts/original namespace/source text in output), naming, tree write.

### P6-03 `crates/build-orchestration`

`BuildRequest`/`BuildOutcome` runner: spawns Gradle with `ANDROID_HOME` + isolated `GRADLE_USER_HOME`, captures the full log, verifies the expected APK exists (a green build with a missing APK is reported as a failure — never fabricated), hashes the artifact, and serializes `build-report.json` (status/apk path/sha256/bytes/log tail; failure tails preserved verbatim). 3 unit tests (tool-missing, env-missing, report shapes).

### CLI `arf generate <apk>`

Pipeline: ensure spec (runs Phase 3+5 inline when the run dir has none) → generate 16-file project → write generated-project evidence record (file manifest with per-file digests + provenance) → Gradle build → `build-report.json` + summary. Exit 0 on successful build.

## 3. Verification

| Check | Result |
|---|---|
| Workspace `cargo test` | **74 passed, 0 failed** |
| `scripts/validate_phase6.py` | **ALL PASS** |
| Phase 2/3/4/5 harness regression | ALL PASS ×4 |

Harness detail: real Gradle build succeeds and the APK's recorded sha256 matches the file byte-for-byte; every spec screen has a Composable; every spec nav edge has a route + a trigger-named navigate helper; `Note` fields and `NoteRepository` operations all present; manifest carries the spec permissions + label; every generated file has the ARF provenance header + run_id; clean-room scan clean (no jadx artifacts, original namespace, or decompiled source text; spec-derived names like `openDetail`/`loadNotes` are allowed by design — they come from the spec, not the source); README carries the full unknown list; no Room generated.

Mid-run defects caught and fixed by the harness/tests:
1. `app/build.gradle.kts` got replaced by a stub comment (include_str path bug) — the template copy path was rewritten to patch `minSdk`/`targetSdk` in place.
2. Kotlin code generation emitted invalid DSL (`argument {}` instead of `navArgument {}`, an invalid `arguments =` block inside `navigate {}`, and duplicate helper overloads for same-named edges) — all rewritten; verified by actual `compileDebugKotlin` failures going to zero.
3. `Data.kt` lacked run_id provenance — harness caught it; generator fixed.

## 4. Task status vs TASKS.md Phase 6

| ID | Task | Status | Notes |
|---|---|---|---|
| P6-01 | templates/android-kotlin-compose | **DONE** | Builds standalone, zero warnings, APK produced; CI workflow included |
| P6-02 | crates/project-generator | **DONE** | Fixture project compiles; provenance comments on generated code; clean-room test green; no original code/assets copied |
| P6-03 | crates/build-orchestration | **DONE** | Fixture project builds an APK; log + artifact digests recorded in build-report.json |

## 5. Limitations and honest unknowns

1. The generated app is **skeleton-accurate, not pixel-accurate**: screen Composables render titles, arg info lines and navigation affordances; actual layouts/copy are unknown until Phase 4 runtime capture exists (the spec itself carries `runtime_not_run` as a degraded unknown, propagated into the generated README).
2. Repository operations are `TODO(...)` stubs by design — their runtime behavior is a spec unknown; the stubs say so instead of inventing behavior.
3. Workflows are represented as navigation edges and helpers, not yet as executable Maestro flows — that is Phase 7's `P7-01`.
4. The APK is a debug build; release/minify flows are out of scope for Phase 6.
5. Release-signing, proguard, and R8 configurations are absent from the template (only what the spec justifies).

## 6. Files

- Template: `arf/templates/android-kotlin-compose/` (settings/catalog/gradle.properties/app module/manifest/theme/CI)
- Crates: `arf/crates/project-generator`, `arf/crates/build-orchestration`
- CLI: `arf generate` in `arf/crates/cli/src/main.rs`
- Harness: `scripts/validate_phase6.py`
- This report: `arf/docs/reports/phase6-report.md`
