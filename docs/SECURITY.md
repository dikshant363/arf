# SECURITY.md — ARF Threat Model and Boundary Rules

ARF's core input is an **untrusted APK** (the exact artifact an attacker
would choose to weaponize). The five boundary rules below come from the
original architecture brief (§9) and are enforced in code + tests.

## 1. Untrusted APK is data, never instructions

- The APK is parsed with **bounded readers** (`apk-intake`): zip-bomb
  guards (declared-size vs actual, total-uncompressed cap), CRC
  validation, zip-slip (entry names containing `..`/absolute paths)
  rejection, and a not-a-zip fast reject. Rejection fixtures are
  first-class tests (`zip-bomb.apk`, `traversal.apk`, `bad-crc.apk`,
  `not-a-zip.apk`).
- No code path executes anything extracted from the APK. Strings,
  class names, manifest fields are treated as opaque data end-to-end.
- Dex marker scanning reads **bounded prefixes** (64 MiB per dex) for
  framework detection, not full-buffer trust.

## 2. Subprocess sandboxing (jadx / apktool / gradle / maestro)

- Every external tool runs as a **pinned binary** from
  `research/tools/` (jadx 1.5.7, apktool 3.0.3, maestro pinned home;
  gradle from the pinned distribution). No PATH-pickup of tools.
- Tool output is captured (piped) — never interpolated into shells.
  No `sh -c` with tool-derived strings anywhere in the codebase.
- Each tool gets a bounded timeout (`build-orchestration` 900 s,
  maestro 300 s) and a private working directory; concurrent runs use
  per-run `GRADLE_USER_HOME` (daemon registry isolation, Phase 8).
- Tool input paths are constructed from OUR constants plus the
  content-derived run id — never from APK-controlled strings other
  than the sha256 hex (charset-safe by construction).

## 3. Emulator isolation

- Runtime validation (maestro flows) executes the GENERATED app, never
  the untrusted input APK: the input binary is decompiled and modeled,
  and only our generated Kotlin (from the audited template) is built and
  installed. This is the key isolation property: untrusted code never
  runs; what runs is code we wrote from the template plus spec-derived
  screen names.
- The sandbox has no device/emulator by default: the device check
  reports BLOCKED (honest condition) instead of pretending to run.
  When a device exists (future), the flows must run against an
  emulator with no host-network access beyond the tool pin.

## 4. Secrets hygiene

- The pipeline needs **no credentials** to do its job: everything is
  local/offline. No tokens are read, stored, or logged.
- Evidence records and reports contain digests and paths only — never
  environment content. `never print credentials` is enforced by review
  and by the fact that no code path reads secret-bearing env vars
  (grep-auditable: the only env vars consumed are documented tool
  homes: `ANDROID_HOME`, `ARF_GRADLE_HOME`, `ARF_BUILD_MUTEX_DIR`).

## 5. Dependency hygiene (offline-first)

- Zero external Rust dependencies by design (ADR-002): the whole
  pipeline is std-only Rust + pinned external tools. There is no
  crates.io supply chain to poison, no network fetch at build time.
- External tool jars are pinned by digest in
  `research/tools/` (apktool 3.0.3; jadx 1.5.7; maestro), and the
  gradle distribution is a pinned local dist with a local dependency
  cache (`ARF_GRADLE_HOME`) — no dependency resolution from the
  network during builds.

## Incident notes (post-mortems recorded honestly)

- Phase 8: two concurrent gradle daemons (2×2 GiB heaps) exceeded the
  4 GiB cgroup and killed each other mid-build. Fix: builds serialized
  through a global mutex + template heap lowered to 1 GiB. Recorded in
  `phase8-report.md`; the sandbox constraint is documented, not hidden.
- Phase 9: kill-and-resume must not trust half-written JSON: stage
  markers count as DONE only when they PARSE (`reliability/resume.rs`).
