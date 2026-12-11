//! Integration: parse the apktool-built fixture manifest with the Rust AXML
//! parser and assert every expected fact (TASKS.md P2-01/P2-03).

#[test]
fn fixture_manifest_facts() {
    let apk = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/arf-notes-fixture.apk");
    if !apk.exists() {
        // fixture not built yet in this environment
        eprintln!("fixture missing: {:?}", apk);
        return;
    }
    let zip = arf_apk_intake::zip::ZipFile::open(&apk).expect("zip open");
    let me = zip
        .entries()
        .iter()
        .find(|e| e.name() == "AndroidManifest.xml")
        .expect("manifest entry");
    let raw = zip.read_entry(me, 4 * 1024 * 1024).expect("manifest read");
    let m = arf_apk_intake::axml::parse_manifest(&raw).expect("axml parse");

    assert_eq!(m.package, "dev.arf.fixture.notes");
    assert_eq!(m.version_name.as_deref(), Some("1.0.0"));
    assert_eq!(m.version_code, Some(1));
    assert_eq!(m.min_sdk, Some(24));
    assert_eq!(m.target_sdk, Some(34));
    assert_eq!(m.application_label.as_deref(), Some("ARF Notes Fixture"));
    assert_eq!(m.activities.len(), 2);
    let main = m.activities.iter().find(|c| c.name.contains("MainActivity")).expect("MainActivity");
    assert!(main.exported);
    assert!(main.is_launcher);
    let main_filters = &main.intent_filters;
    assert_eq!(main_filters.len(), 1);
    assert!(main_filters[0].actions.contains(&"android.intent.action.MAIN".to_string()));
    assert!(main_filters[0].categories.contains(&"android.intent.category.LAUNCHER".to_string()));
    let detail = m.activities.iter().find(|c| c.name.contains("NoteDetailActivity")).expect("Detail");
    assert!(!detail.exported);
    assert!(!detail.is_launcher);
    assert_eq!(m.permissions.len(), 2);
    let names: Vec<&str> = m.permissions.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"android.permission.INTERNET"));
    assert!(names.contains(&"android.permission.CAMERA"));
    assert_eq!(m.uses_features, vec!["android.hardware.camera".to_string()]);
    assert!(!m.debuggable);
    assert!(m.allow_backup);
    assert!(!m.cleartext_traffic);
    assert_eq!(m.services.len(), 0);
    assert_eq!(m.receivers.len(), 0);
    assert_eq!(m.providers.len(), 0);
}
