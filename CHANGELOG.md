# Changelog

## 0.9.0 — Phase 9 (reliability + documentation) — 2026-12-10
- `arf resume`: kill-and-resume from disk truth; torn stage markers re-run
  (marker DONE requires parse). Integration: `arf-reliability` crate
  (14 tests) with cleanup audit (temp dirs, stale locks, zombie-aware
  orphan reaping) and canonical report comparison for reproducibility.
- Docs suite completed: README (quickstart mirrors e2e), ARCHITECTURE
  (crate map), SECURITY (5 boundary rules), TESTING (tiers + fixture
  policy), CONTRIBUTING, OPERATIONS (runbook), ADRs 001-006, CHANGELOG.

## 0.8.0 — Phase 8 (multi-project orchestration)
- `arf orchestrate`: concurrent isolated runs, JSONL journal behind a
  mkdir-atomic lock, bounded retry, error isolation; second owned fixture
  (tasks app, different navigation); per-app generated identity (appId
  derived from source package); gradle builds serialized + 1024m heap.

## 0.7.0 — Phase 7 (validation)
- Maestro flow synthesis, blocked-not-failed device semantics, repair
  loop, honest coverage reports.

## 0.6.0 — Phase 6 (generation + build)
- Spec → Kotlin/Compose project; decisions + carried-unknowns ledgers;
  gradle build orchestration (pinned dist, no-daemon).

## 0.5.0 — Phase 5 (specification)
- spec.json: screens/workflows/features/entities + unknowns ledger.

## 0.4.0 — Phase 4 (workflow discovery)
- Nav constants, intent edges, workflow extraction from smali.

## 0.3.0 — Phase 3 (static analysis)
- jadx orchestration + ground-truth extraction.

## 0.2.0 — Phase 2 (intake)
- Bounded zip reader, inventory, rejection guards, framework detection.

## 0.1.0 — Phases 0-1 (bootstrap)
- Workspace, schemas, evidence store, security docs, ADR scaffolding.
