# Phase 2 Report — APK Intake and Framework Detection

**Project:** Android Recreation Factory (ARF)
**Date:** 2026-12-09
**Stage of work:** Phase 2 of the 9-phase plan (TASKS.md)
**Exit criterion under test:** `arf intake <fixture.apk>` prints a schema-valid
inventory + framework verdict with evidence IDs — **met**, see §3.

---

## 1. What was built

A Rust Cargo workspace (`arf/`, zero external crates — pure `std`, offline-first
per ARCHITECTURE.md §12 and ADR-002/004) implementing the first two pipeline
stages:

| Crate | Contents |
|---|---|
| `crates/core` | `RunId`/`EvidenceId` typed IDs, `ArfError` taxonomy (Blocking/Degraded/ToolUnavailable/Invalid/Io), hand-rolled SHA-256 (FIPS 180-4) + CRC-32, JSON string escaping, ISO-8601 timestamps, stage-result envelope type |
| `crates/apk-intake` | ZIP reader (EOCD + central-directory parse, local-header cross-check, CRC-32 verification), RFC 1951 DEFLATE decoder, zip-bomb / traversal / entry-count / size guards with typed rejections, binary AndroidManifest.xml (AXML) parser (string pool, namespaces, start/end elements, typed attribute values) |
| `crates/framework-detection` | Entry-name + dex-string marker scan over 11 frameworks with weighted confidence scoring and per-signal justification strings |
| `crates/cli` | `arf intake <apk>` — quarantine-style run directory, evidence records, `inventory.json` emission |

Toolchain: rustc/cargo 1.100.1 installed user-local (project `.cargo`/`.rustup`,
no system changes; `sudo` unavailable in sandbox).

## 2. Verification performed (all commands rerun and passing)

| Check | Command | Result |
|---|---|---|
| Unit tests (sha256 vectors, inflate round-trips incl. dynamic-Huffman + output-limit guard, zip CRC/parse, framework markers, id formats, JSON escaping) | `cargo test` | **26/26 pass** |
| Fixture-family e2e (table-driven from `expected-facts.json`) | `cargo test --test fixture_family` | pass (11 fixtures: 7 accepted with correct facts, 4 rejected with typed reasons) |
| AXML parser vs real aapt2-produced manifest | `cargo test --test axml_fixture` | pass (package, versions, SDK levels, label, launcher intent-filter, permissions, features, risk flags) |
| Framework verdicts (Compose/Kotlin-XML/Flutter/RN/Unity/deflate variants) | `cargo test --test fixture_verdicts` | pass with confidence scores |
| JSON-Schema validation of `inventory.json` + all 3 evidence records + payload digests, 6 fixtures | `python3 scripts/validate_phase2.py` | **ALL PASS** |
| apktool 3.0.3 cross-check: decode vs ARF parse, 14 manifest facts, digest-pinned jar | `python3 scripts/crosscheck_apktool.py` | **ALL MATCH** |

### 2.1 Rejection fixtures (safety guards verified)

`zip-bomb.apk` (claims 4 GiB single entry) → rejected "single entry uncompressed
size exceeds limit"; `traversal.apk` (`../../etc/passwd` entry) → "unsafe entry
name"; `bad-crc.apk` → "crc mismatch"; `not-a-zip.apk` → "not a zip archive".

## 3. Exit-criteria demonstration

```
$ arf intake tests/fixtures/arf-notes-kotlin-compose.apk --run-dir /tmp/arf-run1
run_id:            run-21f1abb5-6ba7-1f04-a488-d6e0cb558895
apk_sha256:        21f1abb56ba78ac6...
package:           dev.arf.fixture.notes
dex_files:         1
framework:         kotlin_jetpack_compose (confidence 1.00)
evidence_records:  3
```

`inventory.json` validates against `apk-inventory.schema.json` (Draft 2020-12
with `$ref` into `common.json`); evidence records validate against
`evidence.schema.json`; each record is content-addressed with a verified
payload digest.

## 4. Task status vs TASKS.md Phase 2

| ID | Task | Status | Notes |
|---|---|---|---|
| P2-01 | Golden fixture APK | **DONE (adapted)** | fixture family generated via apktool 3.0.3 + aapt2 from a source manifest (SHA-256 recorded). Full Kotlin-source app build (2-3 screens with navigation) deferred: no Android SDK/Gradle in sandbox — recorded as a limitation, not silently skipped |
| P2-02 | apktool wrapper + digest pin | **DONE** | `scripts/crosscheck_apktool.py` pins jar SHA-256 `dbf930b0…`, uses `--no-src` (synthetic marker dexes are not valid bytecode; manifest facts are what is compared) |
| P2-03 | crates/apk-intake | **DONE** | schema-valid inventory, zip/axml/inflate/guards; oversized + bomb + traversal + bad-CRC rejected safely |
| P2-04 | Format parsers (ADR-002) | **DONE (scope cut)** | ZIP + DEFLATE + AXML fully implemented in std Rust; DEX full parser intentionally not needed for Phase 2 (detection reads dex bytes as bounded marker scan, dex declared out-of-scope as unknown when absent) |
| P2-05 | crates/framework-detection | **DONE** | Kotlin/Compose, Kotlin-XML, Flutter, RN, Unity detected with confidence scores + signal strings; markers for Cordova/Xamarin/Godot/Hermes in unit tests |

## 5. Limitations and honest unknowns (carried forward)

1. **Fixture provenance:** the framework variants embed *synthetic marker
   dexes* (not executable bytecode) — sufficient for detection testing, stated
   explicitly in `expected-facts.json` notes.
2. **Certificate fingerprints:** `certificate_fingerprints` is empty; v2/v3
   APK Signing Block parsing is not implemented (no apksigner in sandbox).
   Recorded as an inventory unknown, not a silent gap.
3. **Manifest-only base fixture has no dex** → framework verdict is honestly
   "no dex code — app logic location unknown" with low confidence, not a guess.
4. **Real Kotlin-source fixture app** (P2-01 original form) requires Android
   SDK + Gradle; the sandbox has neither. Deferred to Phase 6 host or a
   follow-up with network access.
5. `min_confidence` for kotlin_xml_views is 0.5 — driven by two markers; a
   real app would also have layout resources (Phase 3 static analysis will
   strengthen this).
6. iOS/`usesCleartextTraffic` and other manifest bits not in the schema are
   ignored, not guessed.

## 6. Files

- Code: `arf/` workspace (4 crates, ~1.9k lines), tests in-crate + 3 integration suites
- Fixtures: `arf/tests/fixtures/` (11 APKs + `expected-facts.json`)
- Harnesses: `scripts/make_fixtures.py`, `scripts/validate_phase2.py`,
  `scripts/crosscheck_apktool.py`
- This report: `docs/reports/phase2-report.md` (also delivered as PDF)
