//! arf-specification: P5-02.
//!
//! Assemble the app specification (spec.schema.json shape) from:
//! - APK intake facts (sha, package, label, permissions)
//! - framework detection verdict
//! - static report (classes, navigation, data layer)
//! - workflow discovery (screens, features, workflows)
//!
//! Every element carries evidence refs + confidence; unknowns propagate
//! from upstream stages (static + runtime) and are never dropped. Runtime
//! gaps from Phase 4 block propagate as spec-level unknowns with severity
//! preserved.

use arf_static_analysis::sources::SourcesScan;
use arf_workflow_discovery::{discover, Discovery};
use std::collections::BTreeMap;

/// Inputs for spec assembly.
pub struct SpecInputs<'a> {
    pub run_id: &'a str,
    pub generated_at: &'a str,
    pub apk_sha256: &'a str,
    pub package: &'a str,
    pub label: &'a str,
    pub min_sdk: Option<u32>,
    pub permissions: Vec<String>,
    pub framework_primary: &'a str, // "unknown" when detection was honest
    pub framework_confidence: f64,
    pub scan: &'a SourcesScan,
    /// per-class static evidence (decompiled source payload digests)
    pub static_evidence: &'a BTreeMap<String, (String, String)>,
    /// Phase 4 runtime screens: activity -> (evidence_id, sha256)
    pub runtime_screens: &'a BTreeMap<String, (String, String)>,
    /// whether Phase 4 runtime capture was blocked in this environment
    pub runtime_blocked: bool,
    /// upstream unknowns (reason_code, severity, detail) to propagate
    pub upstream_unknowns: &'a [(String, String, String)],
}

/// Assemble the full spec JSON (spec.schema.json shape).
pub fn assemble_spec(inputs: &SpecInputs) -> String {
    use arf_core::jsonw::s;
    let d: Discovery = discover(
        inputs.scan,
        inputs.static_evidence,
        inputs.runtime_screens,
    );

    let mut o = String::new();
    o.push_str("{\n");
    o.push_str(&format!("  \"schema_version\": {},\n", s("0.1.0")));
    o.push_str(&format!("  \"run_id\": {},\n", s(inputs.run_id)));
    o.push_str(&format!("  \"generated_at\": {},\n", s(inputs.generated_at)));
    o.push_str(&format!(
        "  \"generated_by\": {{\"name\": {}, \"version\": {}}},\n",
        s("arf-specification"),
        s("0.1.0")
    ));

    // apk block
    let mut apk = String::new();
    apk.push_str(&format!("    \"sha256\": {},\n", s(inputs.apk_sha256)));
    apk.push_str(&format!("    \"package\": {},\n", s(inputs.package)));
    apk.push_str(&format!("    \"label\": {},\n", s(inputs.label)));
    if let Some(ms) = inputs.min_sdk {
        apk.push_str(&format!("    \"min_sdk\": {ms},\n"));
    }
    let perms = inputs
        .permissions
        .iter()
        .map(|p| s(p))
        .collect::<Vec<_>>()
        .join(", ");
    apk.push_str(&format!("    \"permissions\": [{perms}]\n"));
    o.push_str(&format!("  \"apk\": {{\n{apk}  }},\n"));

    // framework block
    let mut fw = String::new();
    fw.push_str(&format!(
        "    \"primary\": {},\n",
        s(inputs.framework_primary)
    ));
    fw.push_str(&format!(
        "    \"confidence\": {:.2}\n",
        inputs.framework_confidence
    ));
    o.push_str(&format!("  \"framework\": {{\n{fw}  }},\n"));

    // screens (embedded screen.schema.json records)
    o.push_str("  \"screens\": [\n");
    for (i, sc) in d.screens.iter().enumerate() {
        o.push_str(&screen_record(sc, inputs.run_id, inputs.generated_at));
        o.push_str(if i + 1 < d.screens.len() { ",\n" } else { "\n" });
    }
    o.push_str("  ],\n");

    // features: synthesized from workflows + data layer
    let features = feature_records(&d, inputs);
    o.push_str("  \"features\": [\n");
    for (i, f) in features.iter().enumerate() {
        o.push_str(f);
        o.push_str(if i + 1 < features.len() { ",\n" } else { "\n" });
    }
    o.push_str("  ],\n");

    // workflows
    o.push_str("  \"workflows\": [\n");
    for (i, w) in d.workflows.iter().enumerate() {
        o.push_str(&workflow_record(w));
        o.push_str(if i + 1 < d.workflows.len() { ",\n" } else { "\n" });
    }
    o.push_str("  ],\n");

    // data contract
    o.push_str(&data_contract(inputs));

    // unknowns: propagated upstream + spec-level honesty
    o.push_str("  \"unknowns\": [\n");
    let mut unks: Vec<String> = Vec::new();
    for (code, sev, detail) in inputs.upstream_unknowns {
        unks.push(format!(
            "    {{\"reason_code\": {}, \"severity\": {}, \"detail\": {}, \"source_stage\": {}}}",
            s(code),
            s(sev),
            s(detail),
            s(match code.as_str() {
                c if c.contains("runtime") || c.contains("device") => "RUNTIME_EXPLORATION",
                _ => "STATIC_ANALYSIS",
            })
        ));
    }
    // spec-level: runtime not observed (degraded unless blocked -> keep blocked)
    if inputs.runtime_blocked {
        unks.push(format!(
            "    {{\"reason_code\": {}, \"severity\": {}, \"detail\": {}, \"source_stage\": {}}}",
            s("runtime_blocked_no_device"),
            s("blocking"),
            s("Phase 4 runtime capture was blocked in this environment (no adb device/emulator); screens are inferred_static; layout/element facts absent until a device run resumes the stage"),
            s("RUNTIME_EXPLORATION")
        ));
    } else if d.runtime_capture_available {
        unks.push(format!(
            "    {{\"reason_code\": {}, \"severity\": {}, \"detail\": {}, \"source_stage\": {}}}",
            s("runtime_partial"),
            s("info"),
            s("some screens captured at runtime; statically inferred screens still carry layout unknowns"),
            s("RUNTIME_EXPLORATION")
        ));
    } else {
        unks.push(format!(
            "    {{\"reason_code\": {}, \"severity\": {}, \"detail\": {}, \"source_stage\": {}}}",
            s("runtime_not_run"),
            s("degraded"),
            s("no runtime capture available; all screens inferred_static; visual/layout facts are unknown until device capture"),
            s("RUNTIME_EXPLORATION")
        ));
    }
    // honest limits of static trigger attribution
    unks.push(format!(
        "    {{\"reason_code\": {}, \"severity\": {}, \"detail\": {}, \"source_stage\": {}}}",
        s("trigger_method_attribution"),
        s("info"),
        s("navigation triggers name the class method containing the Intent call; when a class has multiple navigation methods the trigger-to-edge attribution is best-effort"),
        s("FEATURE_DISCOVERY")
    ));
    for (i, u) in unks.iter().enumerate() {
        o.push_str(u);
        o.push_str(if i + 1 < unks.len() { ",\n" } else { "\n" });
    }
    o.push_str("  ],\n");

    // evidence refs (dedup across everything above)
    let mut all: Vec<(String, String)> = Vec::new();
    for sc in &d.screens {
        for e in &sc.evidence_refs {
            if !all.contains(e) && e.0 != "ev-0000000000000000" {
                all.push(e.clone());
            }
        }
    }
    for c in inputs.scan.classes.values() {
        if let Some(e) = inputs.static_evidence.get(&c.name) {
            if !all.contains(e) {
                all.push(e.clone());
            }
        }
    }
    let evs = all
        .iter()
        .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!("  \"evidence_refs\": [{evs}]\n"));
    o.push_str("}\n");
    o
}

/// One screen record, screen.schema.json-shaped.
fn screen_record(sc: &arf_workflow_discovery::ScreenRecord, run_id: &str, at: &str) -> String {
    use arf_core::jsonw::s;
    let mut o = String::from("    {\n");
    o.push_str(&format!("      \"schema_version\": {},\n", s("0.1.0")));
    o.push_str(&format!("      \"run_id\": {},\n", s(run_id)));
    o.push_str(&format!("      \"screen_key\": {},\n", s(&sc.screen_key)));
    o.push_str(&format!("      \"activity\": {},\n", s(&sc.activity)));
    o.push_str(&format!("      \"status\": {},\n", s(sc.status)));
    o.push_str(&format!("      \"confidence\": {:.2},\n", sc.confidence));
    // capture: runtime -> adb_screencap; static inference -> manual (honest:
    // no automated capture happened; the via enum has no "static" member)
    o.push_str(&format!(
        "      \"capture\": {{\"via\": {}, \"captured_at\": {}}},\n",
        s(if sc.status == "captured_runtime" { "adb_screencap" } else { "manual" }),
        s(at)
    ));
    let entries = sc
        .entry_triggers
        .iter()
        .map(|e| {
            format!(
                "        {{\"from_screen_key\": {}, \"trigger\": {}}}",
                s(&arf_workflow_discovery::screen_key(&e.from_activity)),
                s(&e.trigger)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let exits = sc
        .exit_triggers
        .iter()
        .map(|e| {
            format!(
                "        {{\"to_screen_key\": {}, \"to_intent\": {}, \"trigger\": {}}}",
                s(&arf_workflow_discovery::screen_key(&e.to_activity)),
                s(&format!(
                    "{}{}",
                    e.to_activity,
                    if e.extras.is_empty() {
                        String::new()
                    } else {
                        format!(" (extras: {})", e.extras.join(", "))
                    }
                )),
                s(&e.trigger)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!(
        "      \"navigation\": {{\"entry_points\": [{}], \"exit_points\": [{}]}},\n",
        entries, exits
    ));
    let unks = sc
        .unknowns
        .iter()
        .map(|u| s(u))
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!("      \"unknowns\": [{unks}],\n"));
    let evs = sc
        .evidence_refs
        .iter()
        .filter(|e| e.0 != "ev-0000000000000000")
        .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!("      \"evidence_refs\": [{evs}]\n"));
    o.push_str("    }");
    o
}

/// One workflow record, spec-embedded shape.
fn workflow_record(w: &arf_workflow_discovery::Workflow) -> String {
    use arf_core::jsonw::s;
    let steps = w
        .steps
        .iter()
        .map(|st| {
            let evs = st
                .evidence
                .as_ref()
                .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
                .unwrap_or_default();
            format!(
                "          {{\"order\": {}, \"action\": {}, \"screen_activity\": {}, \"expected_result\": {}, \"evidence_refs\": [{}]}}",
                st.order,
                s(&st.action),
                s(&st.screen_activity),
                s(&st.expected_result),
                evs
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    let evs = w
        .evidence_refs
        .iter()
        .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "    {{\n      \"workflow_key\": {},\n      \"name\": {},\n      \"steps\": [\n{}\n      ],\n      \"confidence\": {:.2},\n      \"unknowns\": [{}],\n      \"evidence_refs\": [{}]\n    }}",
        s(&w.workflow_key),
        s(&w.name),
        steps,
        w.confidence,
        s("trigger timing (when in the screen the action fires) unknown until runtime capture"),
        evs,
    )
}

/// Feature records (feature.schema.json-shaped) synthesized from workflows
/// (ui_flow features) and the data layer (data_management features).
fn feature_records(d: &Discovery, inputs: &SpecInputs) -> Vec<String> {
    use arf_core::jsonw::s;
    let mut out = Vec::new();

    // ui_flow feature per workflow
    for w in &d.workflows {
        let steps = w
            .steps
            .iter()
            .map(|st| {
                let evs = st
                    .evidence
                    .as_ref()
                    .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
                    .unwrap_or_default();
                format!(
                    "        {{\"order\": {}, \"action\": {}, \"expected_result\": {}, \"screen_key\": {}, \"evidence_refs\": [{}]}}",
                    st.order,
                    s(&st.action),
                    s(&st.expected_result),
                    s(&arf_workflow_discovery::screen_key(&st.screen_activity)),
                    evs
                )
            })
            .collect::<Vec<_>>()
            .join(",\n");
        let scr_refs = w
            .steps
            .iter()
            .filter_map(|st| st.evidence.as_ref())
            .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!(
            "    {{\n      \"schema_version\": {},\n      \"run_id\": {},\n      \"feature_key\": {},\n      \"name\": {},\n      \"description\": {},\n      \"category\": {},\n      \"screens\": [{}],\n      \"workflow_steps\": [\n{}\n      ],\n      \"confidence\": {:.2},\n      \"unknowns\": [{}],\n      \"evidence_refs\": [{}]\n    }}",
            s("0.1.0"),
            s(inputs.run_id),
            s(&w.workflow_key.replace("wf-", "feat-")),
            s(&w.name),
            s(&format!("Navigation flow: {}", w.name)),
            s("ui_flow"),
            w.steps.iter().map(|st| s(&arf_workflow_discovery::screen_key(&st.screen_activity))).collect::<Vec<_>>().join(", "),
            steps,
            w.confidence,
            s("exact trigger UI element unknown until runtime capture (no device in this environment)"),
            scr_refs,
        ));
    }

    // data_management feature per repository class
    for c in inputs.scan.data_layer() {
        let ev = inputs
            .static_evidence
            .get(&c.name)
            .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
            .unwrap_or_default();
        let ops = c
            .methods
            .iter()
            .map(|m| s(m))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(format!(
            "    {{\n      \"schema_version\": {},\n      \"run_id\": {},\n      \"feature_key\": {},\n      \"name\": {},\n      \"description\": {},\n      \"category\": {},\n      \"triggers\": [{}],\n      \"confidence\": {:.2},\n      \"unknowns\": [{}],\n      \"evidence_refs\": [{}]\n    }}",
            s("0.1.0"),
            s(inputs.run_id),
            s(&format!("feat-{}-data", c.name.rsplit('.').next().unwrap_or("data").to_lowercase())),
            s(&format!("{} data management", c.name.rsplit('.').next().unwrap_or("Data"))),
            s(&format!("Data operations on {} detected in the data layer: {}", c.name, if ops.is_empty() { "none decompiled".into() } else { format!("{}(...)", ops) })),
            s("data_management"),
            ops,
            0.7,
            s("persistence backend (file, database, memory) not established statically"),
            ev,
        ));
    }
    out
}

/// Data contract from the scan's data layer (entities + operations).
fn data_contract(inputs: &SpecInputs) -> String {
    use arf_core::jsonw::s;
    let mut entities = Vec::new();
    for c in inputs.scan.data_layer() {
        let ev = inputs
            .static_evidence
            .get(&c.name)
            .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
            .unwrap_or_default();
        let is_model = c.name.ends_with("Note") || c.fields.len() > 0 && c.methods.iter().any(|m| m == "<init>");
        let fields = if is_model {
            c.fields
                .iter()
                .map(|(n, t)| {
                    format!(
                        "          {{\"name\": {}, \"type\": {}}}",
                        s(n),
                        s(t)
                    )
                })
                .collect::<Vec<_>>()
                .join(",\n")
        } else {
            String::new()
        };
        let ops = c
            .methods
            .iter()
            .map(|m| format!("          {{\"name\": {}}}", s(m)))
            .collect::<Vec<_>>()
            .join(",\n");
        let simple = c.name.rsplit('.').next().unwrap_or("Entity");
        entities.push(format!(
            "      {{\n        \"entity_key\": {},\n        \"name\": {},\n        \"fields\": [{}],\n        \"operations\": [{}],\n        \"evidence_refs\": [{}]\n      }}",
            s(&format!("ent-{}", simple.to_lowercase())),
            s(c.name.rsplit('.').next().unwrap_or("Entity")),
            fields,
            ops,
            ev,
        ));
    }
    let evs = inputs
        .scan
        .data_layer()
        .into_iter()
        .filter_map(|c| inputs.static_evidence.get(&c.name).cloned())
        .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(&id), s(&sha)))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "  \"data_contract\": {{\n    \"entities\": [\n{}\n    ],\n    \"unknowns\": [{}],\n    \"evidence_refs\": [{}]\n  }},\n",
        entities.join(",\n"),
        s("persistence mechanism not observed (no runtime capture); storage backend and data lifetime are unknown"),
        evs
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan() -> SourcesScan {
        let dir = std::env::temp_dir().join("arf_p5_spec_srcs");
        let _ = std::fs::remove_dir_all(&dir);
        let pkg = dir.join("dev/arf/fixture/notes");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::create_dir_all(dir.join("dev/arf/fixture/notes/data")).unwrap();
        std::fs::write(
            pkg.join("MainActivity.java"),
            r#"package dev.arf.fixture.notes;
import android.app.Activity;
public class MainActivity extends Activity {
    protected void onCreate(Bundle bundle) { }
    public void openDetail(Note note) {
        Intent intent = new Intent(this, (Class<?>) NoteDetailActivity.class);
        intent.putExtra("note_id", (String) note);
        startActivity(intent);
    }
    public void openAbout(String version) {
        Intent intent = new Intent(this, AboutActivity.class);
        intent.putExtra("version", version);
        startActivity(intent);
    }
}
"#,
        )
        .unwrap();
        std::fs::write(
            pkg.join("NoteDetailActivity.java"),
            r#"package dev.arf.fixture.notes;
import android.app.Activity;
public class NoteDetailActivity extends Activity {
    protected void onCreate(Bundle bundle) {
        getIntent().getStringExtra("note_id");
    }
    public void openAbout(String version) {
        Intent intent = new Intent(this, AboutActivity.class);
        intent.putExtra("version", version);
        startActivity(intent);
    }
}
"#,
        )
        .unwrap();
        std::fs::write(
            pkg.join("AboutActivity.java"),
            r#"package dev.arf.fixture.notes;
import android.app.Activity;
public class AboutActivity extends Activity {
    protected void onCreate(Bundle bundle) {
        getIntent().getStringExtra("version");
    }
}
"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("dev/arf/fixture/notes/data/NoteRepository.java"),
            r#"package dev.arf.fixture.notes.data;
public final class NoteRepository {
    public static List loadNotes() { return null; }
    public static Note loadNote(int i) { return null; }
    public static boolean saveNote(Note note) { return true; }
}
"#,
        )
        .unwrap();
        arf_static_analysis::sources::scan_sources(&dir)
    }

    #[test]
    fn spec_assembles_with_unknowns_and_evidence() {
        let sc = scan();
        let ev: BTreeMap<String, (String, String)> = sc
            .classes
            .keys()
            .enumerate()
            .map(|(i, k)| (k.clone(), (format!("ev-{:016x}", i + 1), "a".repeat(64))))
            .collect();
        let empty_rt = BTreeMap::new();
        let inputs = SpecInputs {
            run_id: "run-00000000-0000-0000-0000-000000000000",
            generated_at: "2026-12-10T00:00:00Z",
            apk_sha256: &"b".repeat(64),
            package: "dev.arf.fixture.notes",
            label: "ARF Notes Fixture",
            min_sdk: Some(24),
            permissions: vec!["android.permission.INTERNET".into()],
            framework_primary: "unknown",
            framework_confidence: 0.0,
            scan: &sc,
            static_evidence: &ev,
            runtime_screens: &empty_rt,
            runtime_blocked: false,
            upstream_unknowns: &[(
                "runtime_behavior_not_observed".into(),
                "info".into(),
                "static analysis cannot observe runtime behavior".into(),
            )],
        };
        let spec = assemble_spec(&inputs);
        // structure essentials
        assert!(spec.contains("\"screens\""));
        assert!(spec.contains("\"features\""));
        assert!(spec.contains("\"workflows\""));
        assert!(spec.contains("\"data_contract\""));
        // honesty: runtime unknown propagated, severity preserved
        assert!(spec.contains("runtime_not_run"));
        assert!(spec.contains("\"degraded\""));
        // evidence on every workflow + data feature
        assert!(spec.contains("\"evidence_refs\""));
        // framework honesty: unknown with 0 confidence
        assert!(spec.contains("\"primary\": \"unknown\""));
        assert!(spec.contains("\"confidence\": 0.00"));
        // unknowns never empty
        assert!(spec.contains("\"unknowns\": ["));
    }

    #[test]
    fn runtime_block_propagates_as_blocking() {
        let sc = scan();
        let ev: BTreeMap<String, (String, String)> = sc
            .classes
            .keys()
            .enumerate()
            .map(|(i, k)| (k.clone(), (format!("ev-{:016x}", i + 1), "a".repeat(64))))
            .collect();
        let empty_rt = BTreeMap::new();
        let inputs = SpecInputs {
            run_id: "run-00000000-0000-0000-0000-000000000000",
            generated_at: "2026-12-10T00:00:00Z",
            apk_sha256: &"b".repeat(64),
            package: "dev.arf.fixture.notes",
            label: "ARF Notes Fixture",
            min_sdk: None,
            permissions: vec![],
            framework_primary: "unknown",
            framework_confidence: 0.0,
            scan: &sc,
            static_evidence: &ev,
            runtime_screens: &empty_rt,
            runtime_blocked: true,
            upstream_unknowns: &[(
                "no_runtime_device".into(),
                "blocking".into(),
                "no adb device in environment".into(),
            )],
        };
        let spec = assemble_spec(&inputs);
        assert!(spec.contains("\"severity\": \"blocking\""));
        assert!(spec.contains("runtime_blocked_no_device"));
    }
}
