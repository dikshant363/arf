# TESTING.md — Test Strategy and Tiers

## Tiers

| Tier | What | Where | Runs how |
|---|---|---|---|
| Unit | crate-level invariants | `#[cfg(test)]` in each crate's `src/` | `cargo test -p <crate>` |
| Integration | cross-crate stage behavior | `crates/*/tests/` + CLI e2e in harnesses | `cargo test -- --test-threads=1` |
| Security | untrusted-input rejection | unit tier with rejection fixtures | included in unit |
| Acceptance | phase exit criteria, end-to-end | `scripts/validate_phase*.py` | per-phase harness |

Current counts (Phase 9): **workspace `cargo test` = 126 tests, all
green** (+ reliability crate's 14: resume 7, cleanup 7 across cleanup +
repro tiers; repro 4 in `repro.rs`).

## Fixture policy

- Owned fixtures only (built from OUR smali sources with pinned
  apktool 3.0.3): `arf-notes-real.apk` (notes: list→detail→about),
  `arf-notes-real2.apk` (tasks: list→edit→save/cancel→back — Phase 8's
  second navigation style), plus synthetic marker fixtures
  (kotlin-compose / kotlin-xml / flutter / rn / unity / deflate) and
  **rejection fixtures** (zip-bomb, traversal, bad-crc, not-a-zip).
- Ground truth lives beside the fixtures
  (`real-expected.json`, `real2-expected.json`): every fact the static
  analysis must extract, cross-checked by the phase-3 harness.
- Fixture sources are checked in (`tests/fixtures/real-src/`,
  `real2-src/`) so any fixture can be REBUILT from source with the
  pinned apktool jar in `research/tools/` — no opaque blobs.

## Harness map (acceptance tier)

| Harness | Phase | Asserts |
|---|---|---|
| `validate_phase2.py` | 2 | inventory facts, rejection safety, digests |
| `validate_phase3.py` | 3 | jadx ground-truth extraction |
| `validate_phase4.py` | 4 | workflow discovery from smali |
| `validate_phase5.py` | 5 | spec composition + unknowns ledger |
| `validate_phase6.py` | 6 | generated project + gradle build |
| `validate_phase7.py` | 7 | validate loop + coverage honesty |
| `validate_phase8.py` | 8 | concurrent isolation + error isolation |
| `validate_phase9.py` | 9 | kill-and-resume, cleanup audit, reproducibility, docs audit |

Each harness is self-contained (`python3 scripts/validate_phaseN.py`)
and exits non-zero with an enumerated failure list — never a silent pass.

## Failure-path tests (deliberate)

- Rejection fixtures (bad zips) → intake must reject, not crash.
- Torn stage markers → resume must re-run, not trust garbage
  (`resume.rs::torn_marker_counts_as_not_done_stage_reruns`).
- Orphaned child process → cleanup audit reaps it (zombie-aware).
- Stale lock dirs → reclaimed; live locks → kept, reported.
- Retries: bounded, journaled attempts (orchestration crate).
- Concurrent appenders: 8×20 journal events, zero interleaved lines.

## Running everything

```bash
cd arf
cargo test -- --test-threads=1        # unit + integration (126 green)
python3 scripts/validate_phase9.py    # phase-9 acceptance (docs + reliability)
python3 scripts/validate_phase8.py    # heavy: two concurrent gradle builds
```

Note: phase 6/7/8/9 harnesses run real gradle builds (minutes each);
run them when touching those stages, not on every edit.
