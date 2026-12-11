# ARF — Android Recreation Factory

Recreate an Android app's behavior from its APK: intake → static analysis →
specification → Kotlin/Compose project generation → build → validation. Every
stage records content-addressed evidence, and every unknown is carried
forward honestly — never guessed.
[![Architecture diagram of dikshant363/arf](https://gitdiagram.com/dikshant363/arf/diagram.png)](https://gitdiagram.com/dikshant363/arf?utm_source=readme&utm_medium=picture)
**Status:** Phases 0–9 complete (`docs/reports/phase*-report.md`).

[![Live overview](https://img.shields.io/badge/docs-site-3ddc84)](https://arf-dikshant363.vercel.app)

## Documentation

| Document | Contents |
|---|---|
| [`docs/README.md`](docs/README.md) | quickstart (mirrors the e2e flow), stage artifacts, honesty model |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | pipeline diagram + 13-crate map + cross-cutting rules |
| [`docs/OPERATIONS.md`](docs/OPERATIONS.md) | runbook: resume, cleanup audit, journal recovery |
| [`docs/TESTING.md`](docs/TESTING.md) | test tiers and fixture policy |
| [`docs/SECURITY.md`](docs/SECURITY.md) | the five boundary rules (bounded reads, pinned tools, isolation) |
| [`docs/CONTRIBUTING.md`](docs/CONTRIBUTING.md) | how to add a stage/crate without breaking honesty guarantees |
| [`docs/decisions/`](docs/decisions/) | ADRs 001–006 |
| [`docs/reports/`](docs/reports/) | per-phase honest reports (phases 2–9) |
| [`site/`](site/index.html) | static overview site (deployed to Vercel, see `vercel.json`) |

## Repository layout

```
arf/
  crates/          # 13 Rust crates (core, apk-intake, static-analysis, ..., reliability, cli)
  templates/       # android-kotlin-compose project template
  tests/fixtures/  # owned APK fixtures (built locally, gitignored) + ground-truth JSON + smali sources
  docs/            # full documentation suite
  site/            # static docs landing page (Vercel deployment)
```

> **Note on fixtures:** the binary `.apk` fixtures under `tests/fixtures/` are
> built locally from `tests/fixtures/real-src/` and are intentionally not
> stored in git. Regenerate them before running the e2e suite.

## Building

```bash
cargo build --release        # zero external crates — works fully offline
cargo test                   # unit + integration tests
```

## Honesty model (the short version)

- **Unknowns are UNKNOWN** — journaled with severity, never invented.
- **Blocked ≠ failed** — no device means runtime checks are BLOCKED (exit 4),
  and coverage reports state `blocked:` counts.
- **Evidence before claims** — every claim cites an evidence digest; every
  report names its unknowns.

More: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md),
[`docs/OPERATIONS.md`](docs/OPERATIONS.md), [`docs/reports/`](docs/reports/).

## License

Apache-2.0 — see [`LICENSE`](LICENSE).
