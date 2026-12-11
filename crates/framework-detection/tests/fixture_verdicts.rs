//! Integration: framework detection verdicts over the fixture family,
//! driven by tests/fixtures/expected-facts.json (TASKS.md P2-05 acceptance:
//! synthetic markers for Compose / Kotlin-XML / Flutter / RN / Unity detected
//! with confidence scores).

use arf_apk_intake::zip::ZipFile;
use arf_framework_detection::detect_with_entries;
use std::path::{Path, PathBuf};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn find_json_string(raw: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\"", key);
    let idx = raw.match_indices(&pat).next()?;
    let after = &raw[idx.0 + pat.len()..];
    let colon = after.find(':')?;
    let rest = after[colon + 1..].trim_start();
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
fn fixture_framework_verdicts() {
    let facts = std::fs::read_to_string(fixtures_dir().join("expected-facts.json"))
        .expect("expected-facts.json exists (run scripts/make_fixtures.py)");

    let cases = [
        ("arf-notes-kotlin-compose.apk", "kotlin_jetpack_compose", 0.4),
        ("arf-notes-kotlin-xml.apk", "kotlin_xml_views", 0.3),
        ("arf-notes-flutter.apk", "flutter", 0.9),
        ("arf-notes-rn.apk", "react_native", 0.9),
        ("arf-notes-unity.apk", "unity", 0.9),
        ("arf-notes-deflate.apk", "kotlin_jetpack_compose", 0.4),
    ];

    for (name, exp_fw, min_conf) in cases {
        let apk = fixtures_dir().join(name);
        assert!(apk.exists(), "{name} fixture present");
        // cross-check expected facts file agrees with the table above
        let needle = format!("\"{}\"", name);
        let start = facts.find(&needle).unwrap();
        let section_start = facts[start..].find('{').unwrap() + start;
        let mut depth = 0i32;
        let mut end = facts.len();
        for (i, c) in facts[section_start..].char_indices() {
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
        let section = &facts[section_start..end];
        if let Some(rec_fw) = find_json_string(section, "framework_primary") {
            assert_eq!(rec_fw, exp_fw, "{name}: facts file vs table mismatch");
        }

        let zip = ZipFile::open(&apk).unwrap();
        let entry_names: Vec<String> = zip.entries().iter().map(|e| e.name().to_string()).collect();
        let mut dex = Vec::new();
        let mut dex_count = 0usize;
        for e in zip.entries() {
            if e.name().starts_with("classes") && e.name().ends_with(".dex") {
                dex_count += 1;
                dex.push((e.name().to_string(), zip.read_entry(e, 1 << 26).unwrap()));
            }
        }
        let det = detect_with_entries(&entry_names, &dex, dex_count, &[]);
        let (fw, conf) = det
            .primary
            .clone()
            .unwrap_or_else(|| panic!("{name}: expected {exp_fw}, got none"));
        assert_eq!(fw.as_str(), exp_fw, "{name}: framework");
        assert!(conf >= min_conf, "{name}: confidence {conf} < {min_conf}");
        assert!(
            !det.results[0].signals.is_empty(),
            "{name}: signals recorded"
        );
    }
}

#[test]
fn base_fixture_is_webview_or_unknown() {
    // manifest-only base: no dex, framework unknown or weak webview signal;
    // primary must be None or hybrid_webview with low confidence; unknowns must
    // be non-empty (honest-unknowns discipline).
    let apk = fixtures_dir().join("arf-notes-fixture.apk");
    let zip = ZipFile::open(&apk).unwrap();
    let names: Vec<String> = zip.entries().iter().map(|e| e.name().to_string()).collect();
    let det = detect_with_entries(&names, &[], 0, &[]);
    if let Some((fw, conf)) = &det.primary {
        assert_eq!(fw.as_str(), "hybrid_webview");
        assert!(*conf < 0.5, "manifest-only must stay low-confidence");
    }
    assert!(!det.unknowns.is_empty(), "unknowns recorded");
}
