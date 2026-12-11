# OPERATIONS.md — Runbook

## Everyday commands

```bash
arf doctor                          # env check (tools, SDK, gradle dist)
arf intake a.apk --run-dir D        # stage 1 (also standalone)
arf spec a.apk --run-dir D --jadx-home J   # stages 2-3
arf generate a.apk --run-dir D     # stages 4-5 (build included)
arf validate a.apk --run-dir D     # stage 6 (flows + coverage)
arf orchestrate a.apk b.apk --run-dir D    # concurrent full pipelines
arf resume a.apk --run-dir D        # crash recovery (see below)
```

Required env for build stages: `ARF_GRADLE_HOME` (warm dependency
cache, default `/tmp/gradle-home`); `ANDROID_HOME` if the SDK is not
at the pinned path.

## Interpreting exit codes

| Code | Meaning | Action |
|---|---|---|
| 0 | ok | — |
| 1 | error (tool missing, unreadable apk...) | read stderr line |
| 3 | orchestration: an isolated sibling run failed | inspect that run's `run.log` |
| 4 | BLOCKED (no device for runtime checks) | expected in the sandbox; see coverage-report `blocked:` lines |

`blocked` is a journaled, honest condition — NOT a failure. The
coverage report distinguishes `blocked:` (cannot verify here) from
`unknown:` (evidence gap) and lists limitations.

## Crash recovery (kill-and-resume)

Kill the process anywhere; the run dir keeps per-stage artifacts. Then:

```bash
arf resume a.apk --run-dir D
```

- It reads DISK truth: a stage is DONE only when its marker artifact
  exists AND parses. A torn marker (crash mid-write) re-runs.
- It prints `completed stages (verified on disk)` and `stages to run`,
  executes the remaining stages in order, and finishes with the
  **cleanup audit**: temp dirs removed, stale locks reclaimed, live
  locks kept, orphaned processes reaped — each enumerated.
- On a completed run it prints `nothing to do` and exits 0
  (idempotent).

## Orchestration notes (multi-APK)

- Each APK gets `<run-dir>/<run-id>/` with its own copies of inputs,
  spec, generated project, evidence, and log (`run.log` — no console
  interleaving; read per-run logs).
- Gradle builds are globally serialized (sandbox memory bound: two
  2-GiB daemons killed each other; heap is 1024 m now). Other stages
  stay concurrent.
- The orchestration journal (`_state/orchestration.journal.jsonl`)
  records started/finished/failed/retry events per run; torn tail
  lines are counted and reported by readers, never silently dropped.
- A failing sibling (corrupt APK) is retried once then failed
  ISOLATED — good runs complete; exit code 3 signals it.

## Troubleshooting

| Symptom | Likely cause | Fix |
|---|---|---|
| `daemon has disappeared` in build log | memory pressure from concurrent gradle JVMs | ensure orchestrate (serialized builds + 1024m heap); kill stray `GradleDaemon` processes |
| `not a zip archive` | corrupt input | intentional rejection; check the input |
| `lock timeout` in orchestration | crashed run left a stale lock | locks self-heal via dead-pid detection; if not, `arf resume` audits and reclaims |
| `blocked: no runtime device` | sandbox has no emulator | expected; device-dependent checks remain blocked, all others ran |
| disk filling | old run dirs + gradle caches | clean `/tmp/arf-*` run dirs you no longer need; keep `ARF_GRADLE_HOME` warm |
