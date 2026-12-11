# ARF — Android Recreation Factory

Recreate an Android app's behavior from its APK: intake → static analysis →
specification → Kotlin/Compose project generation → validation. Every stage
records evidence and every unknown is carried honestly — never guessed.

**Status:** Phases 0–9 complete (MVP per `docs/reports/phase*-report.md`).

## Quickstart (mirrors the e2e flow)

```bash
# 0) one-time environment check (tools, SDK, fixtures)
arf doctor

# 1) intake: parse the APK, write inventory.json + evidence
arf intake tests/fixtures/arf-notes-real.apk --run-dir /tmp/arf-run

# 2) spec: jadx decompile -> static report -> spec.json (screens,
#    navigation, features, entities + unknowns ledger)
arf spec tests/fixtures/arf-notes-real.apk --run-dir /tmp/arf-run \
    --jadx-home /home/z/my-project/research/tools/jadx-1.5.7

# 3) generate: spec -> Kotlin/Compose project -> gradle build -> APK
ARF_GRADLE_HOME=/tmp/gradle-home \
arf generate tests/fixtures/arf-notes-real.apk --run-dir /tmp/arf-run \
    --jadx-home /home/z/my-project/research/tools/jadx-1.5.7

# 4) validate: generated APK -> maestro flows -> coverage report
ARF_GRADLE_HOME=/tmp/gradle-home \
arf validate tests/fixtures/arf-notes-real.apk --run-dir /tmp/arf-run

# multi-APK: concurrent full pipelines, isolated workspaces
arf orchestrate a.apk b.apk --run-dir /tmp/arf-batch

# crash recovery: resume a partially-completed run from disk state
arf resume tests/fixtures/arf-notes-real.apk --run-dir /tmp/arf-run
```

Exit codes: `0` ok · `4` blocked (e.g. no device for runtime checks — an
honest, journaled condition, not a failure) · `3` orchestration had an
isolated failing sibling run · `1` error.

## What the stages leave behind (per run dir)

| Stage | Artifacts |
|---|---|
| intake | `inventory.json`, `evidence/` |
| spec | `static/static-report.json`, `spec/spec.json` |
| generate | `generated/` (Gradle project), `build-report.json` |
| validate | `maestro-flows/`, `coverage-report.json`, `repair-report.json` |

Every artifact is content-addressed evidence (`evidence/ev-*`); digests are
in the reports. A stage is DONE only when its marker parses — `arf resume`
re-runs torn stages (see `docs/OPERATIONS.md`).

## Repository layout

```
arf/
  crates/          # 12 Rust crates (core, apk-intake, static-analysis, ...)
  templates/       # android-kotlin-compose project template
  tests/fixtures/  # owned APK fixtures + ground-truth JSON + smali sources
  docs/            # this suite: SECURITY, TESTING, ARCHITECTURE, ADRs, reports
  scripts/         # per-phase validation harnesses (validate_phase*.py)
```

## Honesty model (the short version)

- Unknown facts are UNKNOWN: journaled with severity, not invented.
  (Example: persistence backend unobserved → generated app uses an
  in-memory data layer, decision recorded in `build-report.json`.)
- Blocked ≠ failed: no device means runtime checks are BLOCKED (exit 4),
  coverage reports state `blocked:` counts.
- Every claim has an evidence digest; every report names its unknowns.

More: `docs/ARCHITECTURE.md`, `docs/OPERATIONS.md`, `docs/reports/`.
