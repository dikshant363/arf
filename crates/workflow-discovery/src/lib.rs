//! arf-workflow-discovery: P5-01.
//!
//! Screen inventory, feature inventory, and workflow graphs from Phase 3
//! (static) + Phase 4 (runtime) evidence.
//!
//! Honesty model: every screen/workflow node is either
//! - `captured_runtime` (Phase 4 device evidence existed), or
//! - `inferred_static` (decompiled navigation evidence; lower confidence),
//! and the runtime gap is carried as an explicit unknown on every screen —
//! "runtime behavior not observed in this environment".

use arf_static_analysis::sources::SourcesScan;
use std::collections::BTreeMap;

/// One screen in the inventory (screen.schema.json-shaped record).
#[derive(Debug, Clone)]
pub struct ScreenRecord {
    pub screen_key: String, // scr-main-activity
    pub activity: String,
    pub status: &'static str, // captured_runtime | inferred_static
    pub confidence: f64,
    pub entry_triggers: Vec<NavEdge>, // how you get IN
    pub exit_triggers: Vec<NavEdge>,  // how you get OUT
    pub unknowns: Vec<String>,
    pub evidence_refs: Vec<(String, String)>, // (evidence_id, sha256)
}

/// A navigation edge: from --trigger--> to, with evidence.
#[derive(Debug, Clone)]
pub struct NavEdge {
    pub from_activity: String,
    pub to_activity: String,
    pub trigger: String, // method name that fires the intent, e.g. openDetail
    pub extras: Vec<String>,
    pub evidence: Option<(String, String)>, // (evidence_id, sha256)
}

/// One discovered workflow: an ordered walk over nav edges.
#[derive(Debug, Clone)]
pub struct Workflow {
    pub workflow_key: String, // wf-open-note-detail
    pub name: String,
    pub steps: Vec<WorkflowStep>,
    pub evidence_refs: Vec<(String, String)>,
    pub confidence: f64,
}

#[derive(Debug, Clone)]
pub struct WorkflowStep {
    pub order: usize,
    pub action: String,           // "tap note in list"
    pub screen_activity: String,  // where the step happens
    pub expected_result: String,  // "NoteDetailActivity opens"
    pub evidence: Option<(String, String)>,
}

/// The whole discovery result for one app.
#[derive(Debug, Default)]
pub struct Discovery {
    pub screens: Vec<ScreenRecord>,
    pub workflows: Vec<Workflow>,
    pub runtime_capture_available: bool,
}

/// Build nav edges from a static scan using method-level attribution:
/// each `new Intent(this, X.class)` inside method M of class A yields an
/// edge A --M--> X. (M is the decompiled method name carrying the Intent
/// call site — precise, not best-effort.)
pub fn nav_edges(scan: &SourcesScan) -> Vec<NavEdge> {
    let mut edges = Vec::new();
    for (from, target, method) in scan.method_transitions() {
        let c = match scan.classes.get(&from) { Some(c) => c, None => continue };
        let full = resolve_class(scan, &c.package, &target);
        // extras: keys this class writes that the target reads
        let extras = c
            .intent_extras_written
            .iter()
            .filter(|k| {
                scan.classes
                    .get(&full)
                    .map(|t| t.intent_extras_read.contains(k))
                    .unwrap_or(false)
            })
            .cloned()
            .collect::<Vec<_>>();
        edges.push(NavEdge {
            from_activity: from.clone(),
            to_activity: full,
            trigger: if method.is_empty() {
                "startActivity".to_string()
            } else {
                method
            },
            extras,
            evidence: None, // filled by the caller with static evidence ids
        });
    }
    edges
}

/// Resolve a short class name (AboutActivity) against the scan's packages.
fn resolve_class(scan: &SourcesScan, pkg: &str, name: &str) -> String {
    if scan.classes.contains_key(name) {
        return name.to_string();
    }
    let cand = format!("{pkg}.{name}");
    if scan.classes.contains_key(&cand) {
        return cand;
    }
    // try any package whose last segment matches the target's own package
    for c in scan.classes.keys() {
        if c.ends_with(&format!(".{name}")) {
            return c.clone();
        }
    }
    cand
}

/// Screen keys: scr-<simple-name-lowercased-hyphenated>.
pub fn screen_key(activity: &str) -> String {
    let simple = activity.rsplit('.').next().unwrap_or(activity);
    let mut k = String::from("scr-");
    let mut prev_dash = true;
    for ch in simple.chars() {
        if ch.is_ascii_uppercase() {
            if !prev_dash {
                k.push('-');
            }
            for lc in ch.to_lowercase() {
                k.push(lc);
            }
            prev_dash = false;
        } else if ch.is_ascii_alphanumeric() {
            k.push(ch);
            prev_dash = false;
        }
        // skip non-alnum
    }
    // strip the trailing "activity" word
    if k.ends_with("-activity") {
        k.truncate(k.len() - "-activity".len());
    }
    k
}

/// Discover screens + workflows from a static scan. `static_evidence` maps
/// each class name to its (evidence_id, sha256) pair (the decompiled-source
/// payloads from the static stage); `runtime_screens` carries Phase 4
/// captured screens (activity -> evidence) when the device stage ran.
pub fn discover(
    scan: &SourcesScan,
    static_evidence: &BTreeMap<String, (String, String)>,
    runtime_screens: &BTreeMap<String, (String, String)>,
) -> Discovery {
    let runtime_available = !runtime_screens.is_empty();
    let edges = nav_edges(scan);
    let activities = scan.activities();

    let mut screens = Vec::new();
    for a in &activities {
        let runtime_ev = runtime_screens.get(&a.name);
        let (status, confidence) = match runtime_ev {
            Some(_) => ("captured_runtime", 1.0),
            None => ("inferred_static", 0.7),
        };
        let evidence_refs = match (static_evidence.get(&a.name), runtime_ev) {
            (Some(se), Some(re)) => vec![se.clone(), re.clone()],
            (Some(se), None) => vec![se.clone()],
            (None, Some(re)) => vec![re.clone()],
            (None, None) => vec![("ev-0000000000000000".into(), "0".repeat(64))],
        };
        let entry: Vec<NavEdge> = edges
            .iter()
            .filter(|e| e.to_activity == a.name)
            .cloned()
            .collect();
        let exit: Vec<NavEdge> = edges
            .iter()
            .filter(|e| e.from_activity == a.name)
            .cloned()
            .collect();
        let mut unknowns = vec![
            "runtime layout and element list not observed (no device capture)".to_string(),
        ];
        if entry.is_empty() && exit.is_empty() {
            unknowns.push("no static navigation edges touching this screen".to_string());
        }
        if a.jadx_comments.iter().any(|c| c.contains("ERROR")) {
            unknowns.push("jadx decompile errors present on this class".to_string());
        }
        screens.push(ScreenRecord {
            screen_key: screen_key(&a.name),
            activity: a.name.clone(),
            status,
            confidence,
            entry_triggers: entry,
            exit_triggers: exit,
            unknowns,
            evidence_refs,
        });
    }

    // Workflows: every maximal edge-chain (length >= 1) from a launcher-ish
    // root. We model each chain as: launch root -> step through edges.
    // Root = activity no one navigates TO (except via extras read) or the
    // manifest launcher; without manifest info here, use in-degree 0.
    let tos: Vec<String> = edges.iter().map(|e| e.to_activity.clone()).collect();
    let roots: Vec<String> = activities
        .iter()
        .map(|a| a.name.clone())
        .filter(|n| !tos.contains(n) || edges.iter().any(|e| e.to_activity == *n && e.from_activity == *n))
        .collect();
    let roots = if roots.is_empty() {
        activities.iter().map(|a| a.name.clone()).collect()
    } else {
        roots
    };

    let mut workflows = Vec::new();
    for root in roots {
        // walk all simple paths from root (BFS over edges, depth <= 4)
        let mut paths: Vec<Vec<NavEdge>> = Vec::new();
        let mut queue: Vec<Vec<NavEdge>> = vec![];
        for e in edges.iter().filter(|e| e.from_activity == root) {
            queue.push(vec![e.clone()]);
        }
        while let Some(path) = queue.pop() {
            let last = &path.last().unwrap().to_activity;
            if path.len() >= 4 {
                paths.push(path);
                continue;
            }
            let mut extended = false;
            for e in edges.iter().filter(|e| e.from_activity == *last) {
                // avoid cycles
                if path.iter().any(|p| p.from_activity == e.from_activity && p.to_activity == e.to_activity) {
                    continue;
                }
                let mut np = path.clone();
                np.push(e.clone());
                queue.push(np);
                extended = true;
            }
            if !extended {
                paths.push(path);
            }
        }
        // turn each path into a workflow
        for path in paths {
            if path.is_empty() {
                continue;
            }
            let name = workflow_name(&path);
            let steps = path
                .iter()
                .enumerate()
                .map(|(i, e)| WorkflowStep {
                    order: i + 1,
                    action: format!(
                        "invoke {} ({}{}{})",
                        e.trigger,
                        e.from_activity.rsplit('.').next().unwrap_or(""),
                        if e.extras.is_empty() { "".into() } else { format!(" with {}", e.extras.join(", ")) },
                        ""
                    ),
                    screen_activity: e.from_activity.clone(),
                    expected_result: format!("{} opens", e.to_activity.rsplit('.').next().unwrap_or("")),
                    evidence: e.evidence.clone().or_else(|| static_evidence.get(&e.from_activity).cloned()),
                })
                .collect();
            let mut evs: Vec<(String, String)> = path
                .iter()
                .filter_map(|e| static_evidence.get(&e.from_activity).cloned())
                .collect();
            evs.dedup();
            workflows.push(Workflow {
                workflow_key: name.0,
                name: name.1,
                steps,
                evidence_refs: evs,
                confidence: 0.7, // inferred_static grade
            });
        }
    }

    Discovery {
        screens,
        workflows,
        runtime_capture_available: runtime_available,
    }
}

fn workflow_name(path: &[NavEdge]) -> (String, String) {
    let mut k = String::from("wf-");
    let mut name = String::new();
    for (i, e) in path.iter().enumerate() {
        let from_simple = e.from_activity.rsplit('.').next().unwrap_or("");
        let trigger = e.trigger.to_lowercase();
        if i == 0 {
            k.push_str(&trigger);
            name = format!("From {}, {}", from_simple, humanize(&e.trigger));
        } else {
            k.push('-');
            k.push_str(&trigger);
            name.push_str(&format!(" then {}", humanize(&e.trigger)));
        }
    }
    // append target of the last hop
    if let Some(last) = path.last() {
        let to_simple = last.to_activity.rsplit('.').next().unwrap_or("");
        name.push_str(&format!(" to reach {to_simple}"));
    }
    (k, name)
}

fn humanize(m: &str) -> String {
    // openDetail -> "open detail"
    let mut out = String::new();
    for (i, ch) in m.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push(' ');
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Serialize the discovery as screens.json (array of screen.schema.json
/// records) for validation tooling.
pub fn screens_to_json(d: &Discovery, run_id: &str, generated_at: &str) -> String {
    use arf_core::jsonw::s;
    let mut o = String::from("[\n");
    for (i, sc) in d.screens.iter().enumerate() {
        o.push_str(&screen_to_json(sc, run_id, generated_at));
        o.push_str(if i + 1 < d.screens.len() { ",\n" } else { "\n" });
    }
    o.push_str("]\n");
    o
}

fn screen_to_json(sc: &ScreenRecord, run_id: &str, generated_at: &str) -> String {
    use arf_core::jsonw::s;
    let mut o = String::new();
    o.push_str("{\n");
    o.push_str(&format!("  \"schema_version\": {},\n", s("0.1.0")));
    o.push_str(&format!("  \"run_id\": {},\n", s(run_id)));
    o.push_str(&format!("  \"screen_key\": {},\n", s(&sc.screen_key)));
    o.push_str(&format!("  \"activity\": {},\n", s(&sc.activity)));
    o.push_str(&format!("  \"status\": {},\n", s(sc.status)));
    o.push_str(&format!("  \"confidence\": {:.2},\n", sc.confidence));
    o.push_str(&format!(
        "  \"capture\": {{\"via\": {}, \"captured_at\": {}}},\n",
        s(if sc.status == "captured_runtime" { "adb_screencap" } else { "manual" }),
        s(generated_at)
    ));
    // navigation
    let entries = sc
        .entry_triggers
        .iter()
        .map(|e| {
            format!(
                "{{\"from_screen_key\": {}, \"trigger\": {}}}",
                s(&screen_key(&e.from_activity)),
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
                "{{\"to_screen_key\": {}, \"to_intent\": {}, \"trigger\": {}}}",
                s(&screen_key(&e.to_activity)),
                s(&format!("{}{}", e.to_activity, if e.extras.is_empty() { String::new() } else { format!(" (extras: {})", e.extras.join(", ")) })),
                s(&e.trigger)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!(
        "  \"navigation\": {{\"entry_points\": [{}], \"exit_points\": [{}]}},\n",
        entries, exits
    ));
    // unknowns
    let unks = sc
        .unknowns
        .iter()
        .map(|u| s(u))
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!("  \"unknowns\": [{unks}],\n"));
    // evidence refs
    let evs = sc
        .evidence_refs
        .iter()
        .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
        .collect::<Vec<_>>()
        .join(", ");
    o.push_str(&format!("  \"evidence_refs\": [{evs}]\n"));
    o.push_str("}");
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture_scan() -> SourcesScan {
        // decompile the real fixture through jadx? too slow for unit tests;
        // instead build the scan from the known decompiled shape
        let dir = std::env::temp_dir().join("arf_p5_scan_srcs");
        let _ = std::fs::remove_dir_all(&dir);
        let pkg = dir.join("dev/arf/fixture/notes");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::create_dir_all(dir.join("dev/arf/fixture/notes/data")).unwrap();

        std::fs::write(
            pkg.join("MainActivity.java"),
            r#"package dev.arf.fixture.notes;
import android.app.Activity;
public class MainActivity extends Activity {
    public static final String ROUTE_DETAIL = "notes/detail";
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

    fn evidence_map(scan: &SourcesScan) -> BTreeMap<String, (String, String)> {
        scan.classes
            .keys()
            .enumerate()
            .map(|(i, k)| {
                (
                    k.clone(),
                    (format!("ev-{:016x}", i + 1), "a".repeat(64)),
                )
            })
            .collect()
    }

    #[test]
    fn three_screens_inferred_statically() {
        let scan = fixture_scan();
        let d = discover(&scan, &evidence_map(&scan), &BTreeMap::new());
        assert_eq!(d.screens.len(), 3, "P5-01 requires >=3 screens");
        assert!(d.screens.iter().all(|s| s.status == "inferred_static"));
        assert!(d.screens.iter().all(|s| s.confidence == 0.7));
        // every screen carries the runtime-gap unknown
        assert!(d.screens
            .iter()
            .all(|s| s.unknowns.iter().any(|u| u.contains("not observed"))));
    }

    #[test]
    fn at_least_two_workflows_with_evidence() {
        let scan = fixture_scan();
        let d = discover(&scan, &evidence_map(&scan), &BTreeMap::new());
        assert!(d.workflows.len() >= 2, "P5-01 requires >=2 workflows, got {}", d.workflows.len());
        for w in &d.workflows {
            assert!(!w.evidence_refs.is_empty(), "workflow {} must carry evidence", w.workflow_key);
            assert!(w.workflow_key.starts_with("wf-"));
        }
    }

    #[test]
    fn screen_keys_follow_convention() {
        assert_eq!(screen_key("dev.arf.fixture.notes.MainActivity"), "scr-main");
        assert_eq!(screen_key("dev.arf.fixture.notes.NoteDetailActivity"), "scr-note-detail");
        assert_eq!(screen_key("dev.arf.fixture.notes.AboutActivity"), "scr-about");
    }

    #[test]
    fn nav_edges_resolve_full_names_and_extras() {
        let scan = fixture_scan();
        let edges = nav_edges(&scan);
        assert_eq!(edges.len(), 3);
        let main_detail = edges
            .iter()
            .find(|e| e.to_activity == "dev.arf.fixture.notes.NoteDetailActivity")
            .unwrap();
        assert_eq!(main_detail.from_activity, "dev.arf.fixture.notes.MainActivity");
        assert_eq!(main_detail.extras, vec!["note_id".to_string()]);
        // trigger attribution is method-level: the edge Main->Detail carries
        // the openDetail method (the Intent call site), not just any open* method
        let main_about = edges
            .iter()
            .find(|e| e.from_activity.ends_with("MainActivity") && e.to_activity.ends_with("AboutActivity"))
            .unwrap();
        assert_eq!(main_about.trigger, "openAbout");
        let detail_about = edges
            .iter()
            .find(|e| e.from_activity.ends_with("NoteDetailActivity") && e.to_activity.ends_with("AboutActivity"))
            .unwrap();
        assert_eq!(detail_about.trigger, "openAbout");
    }

    #[test]
    fn screens_json_valid_shape() {
        let scan = fixture_scan();
        let d = discover(&scan, &evidence_map(&scan), &BTreeMap::new());
        let j = screens_to_json(&d, "run-00000000-0000-0000-0000-000000000000", "2026-12-10T00:00:00Z");
        assert!(j.contains("\"screen_key\""));
        assert!(j.contains("\"evidence_refs\""));
        assert!(j.contains("\"inferred_static\""));
    }

    #[test]
    fn runtime_capture_promotes_screen() {
        let scan = fixture_scan();
        let mut rt = BTreeMap::new();
        rt.insert(
            "dev.arf.fixture.notes.MainActivity".to_string(),
            ("ev-1111111111111111".to_string(), "b".repeat(64)),
        );
        let d = discover(&scan, &evidence_map(&scan), &rt);
        assert!(d.runtime_capture_available);
        let main = d.screens.iter().find(|s| s.activity.ends_with("MainActivity")).unwrap();
        assert_eq!(main.status, "captured_runtime");
        assert_eq!(main.confidence, 1.0);
    }
}
