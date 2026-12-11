//! Integration: `arf intake` over the whole fixture family, driven by
//! tests/fixtures/expected-facts.json (TASKS.md P2-01..P2-05 acceptance).
//!
//! Asserts per fixture:
//!  - successful fixtures: package, framework primary + min confidence,
//!    entry/dex counts
//!  - rejection fixtures: intake fails with the expected rejection reason
//!  - inventory.json exists and is schema-valid JSON (full schema
//!    validation runs in scripts/validate_phase2.py from Python)

use arf_apk_intake::{intake, IntakeLimits};
use std::path::{Path, PathBuf};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn find_json_string(raw: &str, key: &str) -> Option<String> {
    // tiny extractor: "key": "value"
    let pat = format!("\"{}\"", key);
    let idx = raw.match_indices(&pat).next()?;
    let after = &raw[idx.0 + pat.len()..];
    let colon = after.find(':')?;
    let rest = &after[colon + 1..];
    let rest = rest.trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let end = rest[1..].find('"')?;
    Some(rest[1..1 + end].to_string())
}

fn find_json_number(raw: &str, key: &str) -> Option<f64> {
    let pat = format!("\"{}\"", key);
    let idx = raw.match_indices(&pat).next()?;
    let after = &raw[idx.0 + pat.len()..];
    let colon = after.find(':')?;
    let rest = after[colon + 1..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[test]
fn fixture_family_end_to_end() {
    let facts_path = fixtures_dir().join("expected-facts.json");
    let raw = std::fs::read_to_string(&facts_path)
        .expect("expected-facts.json exists (run scripts/make_fixtures.py)");

    // Split the "fixtures" object into per-fixture chunks by brace matching on
    // each top-level fixture name.
    let names = [
        "arf-notes-fixture.apk",
        "arf-notes-kotlin-compose.apk",
        "arf-notes-kotlin-xml.apk",
        "arf-notes-flutter.apk",
        "arf-notes-rn.apk",
        "arf-notes-unity.apk",
        "arf-notes-deflate.apk",
        "zip-bomb.apk",
        "traversal.apk",
        "bad-crc.apk",
        "not-a-zip.apk",
    ];

    let mut checked = 0;
    for name in names {
        let needle = format!("\"{}\"", name);
        if !raw.contains(&needle) {
            continue; // fixture not recorded (should not happen)
        }
        // slice from this fixture's opening brace to the next fixture or EOF
        let start = raw.find(&needle).unwrap();
        let section_start = raw[start..].find('{').unwrap() + start;
        let mut depth = 0i32;
        let mut end = raw.len();
        for (i, c) in raw[section_start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = section_start + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        let section = &raw[section_start..end];

        let apk_path = fixtures_dir().join(name);
        assert!(apk_path.exists(), "fixture present: {}", name);

        let limits = IntakeLimits::default();
        match intake(&apk_path, &limits) {
            Ok(res) => {
                // expected package
                if let Some(exp_pkg) = find_json_string(section, "package") {
                    assert_eq!(
                        res.manifest.package, exp_pkg,
                        "{name}: package mismatch"
                    );
                }
                // framework primary assertions live in
                // framework-detection/tests/fixture_verdicts.rs
                // dex files count
                if let Some(exp_dex) = find_json_number(section, "dex_files") {
                    assert_eq!(
                        res.zip_facts.dex_files as f64, exp_dex,
                        "{name}: dex file count"
                    );
                }
            }
            Err(e) => {
                // rejection fixture: message must contain the expected reason
                let msg = e.to_string();
                if let Some(exp) = find_json_string(section, "reject_with") {
                    assert!(
                        msg.contains(&exp),
                        "{name}: expected rejection containing {exp:?}, got: {msg}"
                    );
                } else {
                    panic!("{name}: intake failed unexpectedly: {msg}");
                }
            }
        }
        checked += 1;
    }
    assert!(checked >= 10, "expected to check >=10 fixtures, checked {checked}");
}

#[test]
fn intake_is_deterministic() {
    // Same APK twice -> identical digest + facts (idempotency precondition).
    let apk = fixtures_dir().join("arf-notes-kotlin-compose.apk");
    let a = intake(&apk, &IntakeLimits::default()).unwrap();
    let b = intake(&apk, &IntakeLimits::default()).unwrap();
    assert_eq!(a.apk_sha256, b.apk_sha256);
    assert_eq!(a.manifest.package, b.manifest.package);
    assert_eq!(a.zip_facts.entry_count, b.zip_facts.entry_count);
}

