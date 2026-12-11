# ARCHITECTURE.md — ARF Pipeline and Crate Map

## The pipeline (stage by stage)

```
APK ─▶ intake ─▶ static analysis ─▶ specification ─▶ generator ─▶ build ─▶ validation ─▶ reports
        (P2)        (P3 + P4)           (P5)           (P6)        (P6)      (P7)         (all)
                          ▲ orchestration runs many of these concurrently (P8)
                          ▲ reliability: resume/cleanup/repro wrap the whole thing (P9)
```

Each stage is a crate; each writes content-addressed evidence into the
run directory and a JSON report. Unknowns flow FORWARD through every
stage (never resolved by guesswork).

## Crate map (12 crates)

| Crate | Phase | Role |
|---|---|---|
| `arf-core` | 1 | shared types: run ids, sha256, evidence records, iso8601 |
| `arf-apk-intake` | 2 | bounded zip reader; inventory; rejection guards (bomb/slip/crc) |
| `arf-static-analysis` | 3 | jadx decompile orchestration; smali class graph; ground-truth extractor |
| `arf-framework-detection` | 2/3 | dex/lib marker scanning with confidence + honest unknown verdict |
| `arf-workflow-discovery` | 4 | nav constants, intent edges, workflow extraction from smali |
| `arf-specification` | 5 | spec.json composition: screens/nav/features/entities + unknowns ledger |
| `arf-project-generator` | 6 | spec → Kotlin/Compose project (template + per-app identity derivation) |
| `arf-build-orchestration` | 6 | gradle invocation (pinned dist, no-daemon, private cache, 900 s cap) |
| `arf-validation` | 7 | maestro flow synthesis, run loop, repair loop, coverage honesty |
| `arf-device-integration` | 7 | maestro runner; device presence check; blocked-not-failed semantics |
| `arf-orchestration` | 8 | multi-APK concurrent runner: isolated workspaces, mkdir-atomic lock + JSONL journal, bounded retry, error isolation |
| `arf-reliability` | 9 | stage markers + resume planning; cleanup audit (temp dirs/stale locks/orphan reaping); canonical report comparison |
| `arf-cli` | all | command surface: doctor / intake / static / spec / generate / validate / orchestrate / resume |

## Cross-cutting rules

1. **Evidence before claims.** Every report row names evidence ids;
   evidence records are content-addressed (`ev-<hash>` directories with
   digests). No number in a report exists without a source on disk.
2. **Unknowns ledger.** Each stage appends `(reason_code, severity)`
   entries that the next stage must either resolve with evidence or
   carry forward verbatim. The spec reports them; the generator turns
   them into decisions + honest README notes in the generated project.
3. **Offline-first.** Zero external crates; external tools are pinned
   binaries invoked as subprocesses with captured output and timeouts.
4. **Bounded everything.** Zip reads, dex marker scans, subprocess
   timeouts, retry budgets, journal wait times — every resource has a
   cap; a cap breach is a reportable outcome, not a hang.
5. **Isolation (P8).** Concurrent runs get disjoint workspaces; shared
   state (journal) is serialized behind an inter-process lock with
   crash-tolerant torn-tail reading; gradle builds are globally
   serialized (sandbox memory constraint, documented in phase8-report).

## Data flow example (one run dir)

```
/tmp/run-x/           inventory.json (apk facts)
  static/static-report.json (classes, nav, ground-truth cross-check)
  spec/spec.json (screens + workflows + unknowns)
  generated/ (Kotlin/Compose project, appId derived from source package)
  build-report.json (gradle outcome + decisions ledger)
  maestro-flows/ (per-workflow yaml)
  coverage-report.json / repair-report.json (honest coverage; blocked: lines)
  evidence/ev-* (content-addressed evidence)
```

## Reliability layer (P9)

- **Stage markers:** intake→`inventory.json`, spec→`spec/spec.json`+
  `static/static-report.json`, generate→`generated/`+`build-report.json`,
  validate→`coverage-report.json`+`maestro-flows/`. DONE requires the
  marker to PARSE; torn markers re-run. `arf resume` plans from disk
  truth only.
- **Cleanup audit:** temp dirs removed, stale locks reclaimed (dead
  owner pid), live locks kept+reported, orphaned children killed and
  reaped (zombie-aware). Runs at the end of every resume.
- **Reproducibility:** reports canonicalized (timestamps/durations/log
  tails stripped, key order normalized) so two clean runs digest
  identically.
