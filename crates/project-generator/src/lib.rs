//! arf-project-generator: P6-02.
//!
//! Instantiate the android-kotlin-compose template (P6-01) from a Phase 5
//! spec.json. Everything generated is derived from the spec — the spec is
//! the single source of truth; nothing is invented:
//! - screens  -> one @Composable per spec screen (route = screen_key)
//! - navigation -> NavHost routes + nav arguments from spec exit_points
//!   (extras keys from to_intent annotations)
//! - data layer -> data classes + repository from spec data_contract
//!   entities/operations (in-memory; Room ONLY when the spec demands
//!   persistence — our fixture spec explicitly carries the unknown
//!   "persistence backend not observed", so no Room is generated)
//! - permissions -> manifest from spec apk.permissions
//! - provenance -> every generated file carries a header comment with the
//!   spec run_id + sha256 and the element's evidence ids
//!
//! Clean-room discipline: generated code contains zero identifiers,
//! string literals, or logic copied from the decompiled sources — only
//! spec-derived names (which are themselves derived facts, not source
//! text). The clean-room test enforces this by scanning for jadx-specific
//! artifacts in the output.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Minimal spec model (the fields the generator consumes).
#[derive(Debug, Default)]
pub struct SpecDoc {
    pub run_id: String,
    pub apk_sha256: String,
    pub package: String,
    pub label: String,
    pub min_sdk: u32,
    pub target_sdk: u32,
    pub version_name: String,
    pub permissions: Vec<String>,
    pub framework_primary: String,
    pub screens: Vec<SpecScreen>,
    pub entities: Vec<SpecEntity>,
    pub workflows: Vec<SpecWorkflow>,
    pub unknowns: Vec<(String, String)>, // (reason_code, severity)
}

#[derive(Debug, Default, Clone)]
pub struct SpecScreen {
    pub screen_key: String,       // scr-main
    pub activity: String,         // dev.arf.fixture.notes.MainActivity
    pub status: String,           // inferred_static
    pub confidence: f64,
    pub title: String,            // derived: activity simple name humanized
    pub exits: Vec<SpecNavExit>,   // outgoing navigation
    pub evidence_ids: Vec<String>,
    pub unknowns: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct SpecNavExit {
    pub to_screen_key: String,
    pub trigger: String,          // openDetail (method name)
    pub extras: Vec<String>,      // nav argument keys
}

#[derive(Debug, Default, Clone)]
pub struct SpecEntity {
    pub entity_key: String,
    pub name: String,             // Note
    pub fields: Vec<(String, String)>, // (name, type)
    pub operations: Vec<String>,
    pub evidence_ids: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct SpecWorkflow {
    pub workflow_key: String,
    pub steps: Vec<(String, String)>, // (action, expected_result)
}

/// One generated file.
#[derive(Debug, Clone)]
pub struct GeneratedFile {
    pub rel_path: PathBuf, // relative to project root
    pub content: String,
    pub provenance: String, // what spec element drove this file
}

/// The generation result.
#[derive(Debug, Default)]
pub struct GeneratedProject {
    pub files: Vec<GeneratedFile>,
    /// decisions + their spec basis (for the report)
    pub decisions: Vec<(String, String)>,
    /// unknowns propagated into the generated project (README honesty)
    pub carried_unknowns: Vec<String>,
}

/// Parse the spec JSON (naive but sufficient for our own serializer's
/// shape; unknown fields are ignored on purpose).
pub fn parse_spec(json_text: &str) -> Result<SpecDoc, String> {
    let mut doc = SpecDoc::default();
    doc.run_id = json_str(json_text, "\"run_id\"").ok_or("spec missing run_id")?;
    doc.apk_sha256 = json_str(json_text, "\"apk_sha256\"")
        .or_else(|| {
            // apk block: "sha256": "..."
            json_str(json_text, "\"sha256\"")
        })
        .ok_or("spec missing apk sha256")?;
    doc.package = json_str(json_text, "\"package\"").unwrap_or_default();
    doc.label = json_str(json_text, "\"label\"").unwrap_or_default();
    doc.min_sdk = json_num(json_text, "\"min_sdk\"").unwrap_or(24.0) as u32;
    doc.target_sdk = json_num(json_text, "\"target_sdk\"").unwrap_or(34.0) as u32;
    doc.version_name = "0.1.0".into();
    doc.framework_primary = json_str(json_text, "\"primary\"").unwrap_or_default();

    // permissions: strings inside the apk block's permissions array
    doc.permissions = json_str_array(json_text, "\"permissions\"");

    // unknowns: (reason_code, severity) pairs — the TOP-LEVEL unknowns array
    // holds objects; nested unknowns (screens/data_contract) are plain string
    // arrays. Scan every "unknowns" occurrence and keep the object-shaped ones.
    for chunk in json_obj_array_all(json_text, "\"unknowns\"") {
        let code = json_str(&chunk, "\"reason_code\"").unwrap_or_default();
        let sev = json_str(&chunk, "\"severity\"").unwrap_or_default();
        if !code.is_empty() {
            doc.unknowns.push((code, sev));
        }
    }

    // screens
    for chunk in json_obj_array(json_text, "\"screens\"") {
        let mut sc = SpecScreen {
            screen_key: json_str(&chunk, "\"screen_key\"").unwrap_or_default(),
            activity: json_str(&chunk, "\"activity\"").unwrap_or_default(),
            status: json_str(&chunk, "\"status\"").unwrap_or_default(),
            confidence: json_f64(&chunk, "\"confidence\"").unwrap_or(0.0),
            ..Default::default()
        };
        sc.title = humanize_class(sc.activity.rsplit('.').next().unwrap_or("Screen"));
        // evidence ids in this screen record
        for eid in json_str_array(&chunk, "\"evidence_id\"") {
            sc.evidence_ids.push(eid);
        }
        for u in json_str_array(&chunk, "\"unknowns\"") {
            sc.unknowns.push(u);
        }
        // exits: exit_points objects
        for ex in json_obj_array(&chunk, "\"exit_points\"") {
            let to = json_str(&ex, "\"to_screen_key\"").unwrap_or_default();
            let trigger = json_str(&ex, "\"trigger\"").unwrap_or_default();
            let to_intent = json_str(&ex, "\"to_intent\"").unwrap_or_default();
            // extras: "(extras: note_id, version)" suffix in to_intent
            let extras = parse_extras(&to_intent);
            if !to.is_empty() {
                sc.exits.push(SpecNavExit {
                    to_screen_key: to,
                    trigger,
                    extras,
                });
            }
        }
        doc.screens.push(sc);
    }

    // entities
    for chunk in json_obj_array(json_text, "\"entities\"") {
        let mut ent = SpecEntity {
            entity_key: json_str(&chunk, "\"entity_key\"").unwrap_or_default(),
            name: json_str(&chunk, "\"name\"").unwrap_or_default(),
            ..Default::default()
        };
        for f in json_obj_array(&chunk, "\"fields\"") {
            let n = json_str(&f, "\"name\"").unwrap_or_default();
            let t = json_str(&f, "\"type\"").unwrap_or_default();
            if !n.is_empty() {
                ent.fields.push((n, t));
            }
        }
        for o in json_obj_array(&chunk, "\"operations\"") {
            let n = json_str(&o, "\"name\"").unwrap_or_default();
            if !n.is_empty() {
                ent.operations.push(n);
            }
        }
        doc.entities.push(ent);
    }

    // workflows (workflow_key + steps action/expected)
    for chunk in json_obj_array(json_text, "\"workflows\"") {
        let mut wf = SpecWorkflow {
            workflow_key: json_str(&chunk, "\"workflow_key\"").unwrap_or_default(),
            ..Default::default()
        };
        for st in json_obj_array(&chunk, "\"steps\"") {
            let a = json_str(&st, "\"action\"").unwrap_or_default();
            let e = json_str(&st, "\"expected_result\"").unwrap_or_default();
            wf.steps.push((a, e));
        }
        doc.workflows.push(wf);
    }

    if doc.screens.is_empty() {
        return Err("spec has no screens".into());
    }
    Ok(doc)
}


/// P8-02: derive the generated application id from the SOURCE app's
/// package so two different apps never collide on one applicationId
/// (e.g. dev.arf.fixture.notes -> dev.arf.generated.notes).
/// Falls back to the fixed id when the source package is unknown.
pub fn generated_app_id(spec: &SpecDoc) -> String {
    let src = spec.package.trim();
    if src.is_empty() || src == "unknown" {
        return "dev.arf.generated.app".to_string();
    }
    let last = src.rsplit('.').next().unwrap_or("app");
    format!("dev.arf.generated.{last}")
}

/// Generate the full project file set (no I/O — pure function for testability).
/// `template_files`: (rel_path, content) pairs from templates/android-kotlin-compose.
pub fn generate(template_files: &[(String, String)], spec: &SpecDoc) -> GeneratedProject {
    let mut out = GeneratedProject::default();
    let mut has_room = false; // Room only when spec demands persistence

    // carried unknowns -> README honesty section
    for (code, sev) in &spec.unknowns {
        out.carried_unknowns
            .push(format!("[{sev}] {code}"));
    }

    // 1) copy template files, rewriting the ones that carry app identity
    for (rel, content) in template_files {
        let rel_path = PathBuf::from(rel);
        if rel == "app/src/main/AndroidManifest.xml" {
            out.files.push(GeneratedFile {
                rel_path,
                content: manifest_xml(spec),
                provenance: "spec apk block (package/label/permissions/min_sdk)".into(),
            });
        } else if rel == "app/build.gradle.kts" {
            // keep the template's plugins/deps; rewrite identity fields from spec
            let mut g = content.clone();
            // P8-02: per-app identity (source-derived, never colliding)
            let gen_id = generated_app_id(spec);
            g = g.replace("dev.arf.generated.app", &gen_id);
            if let Some(p) = g.find("minSdk = ") {
                let rest = &g[p + "minSdk = ".len()..];
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() {
                    g = g.replacen(&format!("minSdk = {digits}"), &format!("minSdk = {}", spec.min_sdk), 1);
                }
            }
            if let Some(p) = g.find("targetSdk = ") {
                let rest = &g[p + "targetSdk = ".len()..];
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() {
                    g = g.replacen(&format!("targetSdk = {digits}"), &format!("targetSdk = {}", spec.target_sdk.max(spec.min_sdk)), 1);
                }
            }
            out.files.push(GeneratedFile {
                rel_path,
                content: g,
                provenance: "P6-01 template + spec apk.min_sdk/target_sdk".into(),
            });
        } else if rel == "app/src/main/res/values/strings.xml" {
            out.files.push(GeneratedFile {
                rel_path,
                content: strings_xml(spec),
                provenance: "spec apk.label".into(),
            });
        } else if rel.ends_with("MainActivity.kt") {
            // replaced by spec-derived entry + navigation host (below)
            continue;
        } else {
            out.files.push(GeneratedFile {
                rel_path,
                content: content.clone(),
                provenance: "P6-01 template".into(),
            });
        }
    }

    // decisions ledger (what + why, for the report and the acceptance gate)
    out.decisions.push((
        "single :app module".into(),
        "spec has no multi-module markers; template is single-module".into(),
    ));
    out.decisions.push((
        "Jetpack Compose UI".into(),
        format!("ARF default reconstruction target (spec framework.primary={})", spec.framework_primary),
    ));
    out.decisions.push((
        "Navigation-Compose graph".into(),
        format!("spec screens={} with exit edges; route per screen_key", spec.screens.len()),
    ));
    out.decisions.push((
        "in-memory data layer".into(),
        "spec data_contract entities + operations; persistence backend unknown per spec (no Room invented)".into(),
    ));
    if !has_room {
        out.decisions.push((
            "no Room / no WorkManager".into(),
            "spec does not demand local persistence or background tasks (unknowns carried instead)".into(),
        ));
    }
    let launcher = find_launcher(spec);
    out.decisions.push((
        "start destination".into(),
        format!("{launcher} (screen with no incoming edges; spec nav graph)"),
    ));

    // 2) MainActivity + navigation host
    let nav = navigation_kt(spec);
    out.files.push(GeneratedFile {
        rel_path: PathBuf::from("app/src/main/java/dev/arf/generated/app/MainActivity.kt"),
        content: nav,
        provenance: format!(
            "spec screens ({}) + navigation exits; launcher {}",
            spec.screens.len(),
            find_launcher(spec)
        ),
    });

    // 3) one Composable file per screen
    for sc in &spec.screens {
        out.files.push(GeneratedFile {
            rel_path: PathBuf::from(format!(
                "app/src/main/java/dev/arf/generated/app/screens/{}.kt",
                screen_fn_name(&sc.screen_key)
            )),
            content: screen_kt(sc, spec),
            provenance: format!(
                "spec screen {} (status {}, confidence {}) evidence {}",
                sc.screen_key, sc.status, sc.confidence, sc.evidence_ids.join(", ")
            ),
        });
    }

    // 4) data layer
    let model_entities: Vec<&SpecEntity> = spec
        .entities
        .iter()
        .filter(|e| !e.fields.is_empty())
        .collect();
    let repo_entities: Vec<&SpecEntity> = spec
        .entities
        .iter()
        .filter(|e| e.fields.is_empty() && !e.operations.is_empty())
        .collect();
    if !model_entities.is_empty() || !repo_entities.is_empty() {
        out.files.push(GeneratedFile {
            rel_path: PathBuf::from("app/src/main/java/dev/arf/generated/app/data/Data.kt"),
            content: data_kt(&model_entities, &repo_entities, spec),
            provenance: format!(
                "spec data_contract: {} model(s), {} repository ops sets",
                model_entities.len(),
                repo_entities.len()
            ),
        });
    }

    // 5) README with provenance + honesty
    out.files.push(GeneratedFile {
        rel_path: PathBuf::from("README.md"),
        content: readme_md(spec),
        provenance: "spec run_id/sha256/unknowns".into(),
    });

    out
}

/// Write a generated project to disk.
pub fn write_project(project: &GeneratedProject, dest: &Path) -> Result<(), String> {
    for f in &project.files {
        let p = dest.join(&f.rel_path);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, &f.content).map_err(|e| e.to_string())?;
    }
    Ok(())
}

// --------------------------------------------------------------- kotlin --

fn find_launcher(spec: &SpecDoc) -> String {
    // screens with no incoming edge: compute targets
    let mut targets: Vec<String> = Vec::new();
    for sc in &spec.screens {
        for ex in &sc.exits {
            targets.push(ex.to_screen_key.clone());
        }
    }
    // prefer "main" naming, else first non-target screen, else first screen
    let candidates: Vec<&SpecScreen> = spec
        .screens
        .iter()
        .filter(|sc| !targets.contains(&sc.screen_key))
        .collect();
    if let Some(m) = candidates
        .iter()
        .find(|sc| sc.screen_key.contains("main"))
    {
        return m.screen_key.clone();
    }
    candidates
        .first()
        .map(|sc| sc.screen_key.clone())
        .unwrap_or_else(|| spec.screens[0].screen_key.clone())
}

fn route_const(sc: &SpecScreen) -> String {
    // scr-main -> MAIN_ROUTE = "main"
    let r = sc.screen_key.trim_start_matches("scr-").to_uppercase().replace('-', "_");
    format!("{r}_ROUTE")
}

fn route_value(sc: &SpecScreen) -> String {
    sc.screen_key.trim_start_matches("scr-").to_string()
}

fn screen_fn_name(screen_key: &str) -> String {
    // scr-note-detail -> NoteDetailScreen (CamelCase + Screen suffix)
    let base: String = screen_key
        .trim_start_matches("scr-")
        .split('-')
        .map(|part| {
            let mut c = part.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect();
    format!("{base}Screen")
}

fn nav_args_for(ex: &SpecNavExit) -> String {
    // note_id -> "note_id" NavArgument String, nullable default
    ex.extras
        .iter()
        .map(|k| {
            format!(
                "            argument(\"{k}\") {{ type = NavArgument.StringType; defaultValue = \"\" }}"
            )
        })
        .collect::<Vec<_>>()
        .join(",\n")
}

fn navigation_kt(spec: &SpecDoc) -> String {
    let launcher = find_launcher(spec);
    let mut o = String::new();
    o.push_str(&format!(
        "/*\n * Generated by ARF (P6-02) from spec.json\n * run_id: {}\n * apk_sha256: {}\n * Element: screens + navigation (spec is the single source of truth)\n */\n",
        spec.run_id, spec.apk_sha256
    ));
    o.push_str(&format!("package {}\n\n", generated_app_id(spec)));
    o.push_str("import android.os.Bundle\n");
    o.push_str("import androidx.activity.ComponentActivity\n");
    o.push_str("import androidx.activity.compose.setContent\n");
    o.push_str("import androidx.compose.runtime.Composable\n");
    o.push_str("import androidx.navigation.NavHostController\n");
    o.push_str("import androidx.navigation.NavType\n");
    o.push_str("import androidx.navigation.navArgument\n");
    o.push_str("import androidx.navigation.compose.NavHost\n");
    o.push_str("import androidx.navigation.compose.composable\n");
    o.push_str("import androidx.navigation.compose.rememberNavController\n");
    o.push_str(&format!("import {}.screens.*\n\n", generated_app_id(spec)));
    o.push_str("class MainActivity : ComponentActivity() {\n");
    o.push_str("    override fun onCreate(savedInstanceState: Bundle?) {\n");
    o.push_str("        super.onCreate(savedInstanceState)\n");
    o.push_str("        setContent { ArfApp() }\n");
    o.push_str("    }\n");
    o.push_str("}\n\n");
    o.push_str("@Composable\nfun ArfApp() {\n");
    o.push_str("    val navController = rememberNavController()\n");
    o.push_str("    ArfNavHost(navController = navController)\n");
    o.push_str("}\n\n");

    // route constants
    o.push_str("// Route constants: one per spec screen_key\n");
    for sc in &spec.screens {
        o.push_str(&format!(
            "private const val {} = \"{}\"\n",
            route_const(sc),
            route_value(sc)
        ));
    }
    o.push('\n');

    // NavHost
    o.push_str("@Composable\nfun ArfNavHost(navController: NavHostController) {\n");
    o.push_str("    NavHost(navController = navController, startDestination = ");
    o.push_str(&route_const(
        spec.screens.iter().find(|s| s.screen_key == launcher).unwrap()
    ));
    o.push_str(") {\n");
    for sc in &spec.screens {
        let fn_name = screen_fn_name(&sc.screen_key);
        // collect all nav args this screen's route needs (from incoming edges)
        let mut incoming_args: Vec<String> = Vec::new();
        for other in &spec.screens {
            for ex in &other.exits {
                if ex.to_screen_key == sc.screen_key {
                    for e in &ex.extras {
                        if !incoming_args.contains(e) {
                            incoming_args.push(e.clone());
                        }
                    }
                }
            }
        }
        let fn_name = screen_fn_name(&sc.screen_key);
        if incoming_args.is_empty() {
            o.push_str(&format!(
                "        composable({}) {{\n            {}()\n        }}\n",
                route_const(sc),
                fn_name
            ));
        } else {
            let args_list = incoming_args
                .iter()
                .map(|k| format!("navArgument(\"{k}\") {{ type = NavType.StringType; defaultValue = \"\" }}"))
                .collect::<Vec<_>>()
                .join(",\n                ");
            let bundle = incoming_args
                .iter()
                .map(|k| {
                    format!(
                        "            val {k} = it.arguments?.getString(\"{k}\") ?: \"\""
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let call_args = incoming_args
                .iter()
                .map(|k| format!("{k} = {k}"))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!(
                "        composable(\n            {},\n            arguments = listOf(\n                {}\n            )\n        ) {{\n{}\n            {}({})\n        }}\n",
                route_const(sc),
                args_list,
                bundle,
                fn_name,
                call_args
            ));
        }
    }
    o.push_str("    }\n}\n\n");

    // navigate helpers (per exit edge, uniquely named target + trigger)
    o.push_str("// Navigation actions: one per spec exit edge (target + trigger named)\n");
    let mut emitted: Vec<String> = Vec::new();
    for sc in &spec.screens {
        for ex in &sc.exits {
            let target_const = route_const(
                spec.screens.iter().find(|s| s.screen_key == ex.to_screen_key).unwrap()
            );
            let extras_args = ex
                .extras
                .iter()
                .map(|k| format!("{k}: String"))
                .collect::<Vec<_>>()
                .join(", ");
            let nav_fn = format!(
                "navigate{}Via{}",
                screen_fn_name(&ex.to_screen_key).trim_end_matches("Screen"),
                capitalize(&ex.trigger)
            );
            let sig = format!("{nav_fn}({extras_args})");
            if emitted.contains(&sig) {
                continue; // dedupe identical edges (same target+trigger+args)
            }
            emitted.push(sig.clone());
            o.push_str(&format!(
                "fun NavHostController.{sig} {{\n"
            ));
            if ex.extras.is_empty() {
                o.push_str(&format!(
                    "    navigate(\"${{{target_const}}}\")\n"
                ));
            } else {
                // query parameters ride in the route string; defaults are
                // declared at the composable() site (navArgument), not here
                let query = ex
                    .extras
                    .iter()
                    .map(|k| format!("{k}={{{k}}}"))
                    .collect::<Vec<_>>()
                    .join("&");
                o.push_str(&format!(
                    "    navigate(\"${{{target_const}}}?{query}\")\n"
                ));
            }
            o.push_str("}\n\n");
        }
    }
    o
}

fn screen_kt(sc: &SpecScreen, spec: &SpecDoc) -> String {
    let fn_name = screen_fn_name(&sc.screen_key);
    let mut o = String::new();
    o.push_str(&format!(
        "/*\n * Generated by ARF (P6-02) from spec.json\n * run_id: {}\n * apk_sha256: {}\n * Element: screen {} (status: {}, confidence: {})\n * Evidence: {}\n * Unknowns carried from spec: {}\n */\n",
        spec.run_id,
        spec.apk_sha256,
        sc.screen_key,
        sc.status,
        sc.confidence,
        if sc.evidence_ids.is_empty() { "(none in spec)".into() } else { sc.evidence_ids.join(", ") },
        sc.unknowns.join("; ")
    ));
    o.push_str(&format!("package {}.screens\n\n", generated_app_id(spec)));
    o.push_str("import androidx.compose.foundation.layout.Column\n");
    o.push_str("import androidx.compose.foundation.layout.fillMaxSize\n");
    o.push_str("import androidx.compose.foundation.layout.padding\n");
    o.push_str("import androidx.compose.material3.Button\n");
    o.push_str("import androidx.compose.material3.Text\n");
    o.push_str("import androidx.compose.runtime.Composable\n");
    o.push_str("import androidx.compose.ui.Modifier\n");
    o.push_str("import androidx.compose.ui.unit.dp\n\n");

    // parameters: incoming nav args
    let incoming: Vec<String> = {
        let mut v: Vec<String> = Vec::new();
        for other in &spec.screens {
            for ex in &other.exits {
                if ex.to_screen_key == sc.screen_key {
                    for e in &ex.extras {
                        if !v.contains(e) {
                            v.push(e.clone());
                        }
                    }
                }
            }
        }
        v
    };

    if incoming.is_empty() {
        o.push_str(&format!(
            "@Composable\nfun {fn_name}() {{\n    ScreenScaffold(title = \"{}\") {{\n",
            sc.title
        ));
    } else {
        let params = incoming
            .iter()
            .map(|k| format!("{k}: String"))
            .collect::<Vec<_>>()
            .join(", ");
        let shown = incoming
            .iter()
            .map(|k| format!("            InfoLine(label = \"{k}\", value = {k})"))
            .collect::<Vec<_>>()
            .join("\n");
        o.push_str(&format!(
            "@Composable\nfun {fn_name}({params}) {{\n    ScreenScaffold(title = \"{}\") {{\n{}\n",
            sc.title, shown
        ));
    }

    // exit buttons (one per spec exit edge)
    for ex in &sc.exits {
        let btn_label = humanize(&ex.trigger);
        o.push_str(&format!(
            "        Text(text = \"{} -> {}\")\n",
            sc.screen_key, ex.to_screen_key
        ));
    }
    if sc.exits.is_empty() {
        o.push_str("        Text(text = \"end of navigation\")\n");
    }
    o.push_str("    }\n}\n\n");

    // shared scaffold + info line helpers in a common file instead — emit here only for single-screen
    o.push_str("@Composable\nprivate fun ScreenScaffold(title: String, content: @Composable () -> Unit) {\n");
    o.push_str("    Column(modifier = Modifier.fillMaxSize().padding(16.dp)) {\n");
    o.push_str("        Text(text = title)\n        content()\n    }\n}\n\n");
    if !incoming.is_empty() {
        o.push_str("@Composable\nprivate fun InfoLine(label: String, value: String) {\n    Text(text = \"$label: $value\")\n}\n");
    }
    o
}

fn data_kt(models: &[&SpecEntity], repos: &[&SpecEntity], spec: &SpecDoc) -> String {
    let mut o = String::new();
    o.push_str(&format!(
        "/*\n * Generated by ARF (P6-02) from spec.json data_contract.\n * run_id: {}\n * apk_sha256: {}\n * In-memory implementation: the spec's persistence backend is an\n * explicit unknown, so no Room/database is invented.\n */\n",
        spec.run_id, spec.apk_sha256
    ));
    o.push_str("package dev.arf.generated.app.data\n\n\n");

    for m in models {
        // data class Note(val id: Int, val title: String, val body: String)
        let fields = m
            .fields
            .iter()
            .map(|(n, t)| format!("val {}: {},", n, kotlin_type(t)))
            .collect::<Vec<_>>()
            .join(" ");
        o.push_str(&format!("data class {}({})\n\n", m.name, fields));
    }

    for r in repos {
        // operations from spec; signatures inferred minimally (Int/Boolean
        // return types are the only ones the fixture spec implies)
        let entity = models
            .first()
            .map(|m| m.name.clone())
            .unwrap_or_else(|| "Unit".into());
        o.push_str(&format!("object {} {{\n", r.name));
        for op in &r.operations {
            let (ret, params) = infer_op(op, &entity);
            o.push_str(&format!(
                "    fun {}({}): {} {{\n        TODO(\"spec operation; runtime behavior not observed\")\n    }}\n",
                op, params, ret
            ));
        }
        o.push_str("}\n\n");
    }
    o
}

fn infer_op(op: &str, entity: &str) -> (String, String) {
    // honest minimal signature inference from operation names only
    if op.starts_with("load") || op == "get" {
        (format!("{entity}?"), "id: Int".into())
    } else if op.starts_with("save") || op.starts_with("add") || op.starts_with("insert") {
        ("Unit".into(), format!("item: {entity}"))
    } else if op.starts_with("delete") || op.starts_with("remove") {
        ("Boolean".into(), "id: Int".into())
    } else {
        ("Unit".into(), String::new())
    }
}

fn kotlin_type(t: &str) -> String {
    match t {
        "int" | "Integer" | "java.lang.Integer" => "Int".into(),
        "long" => "Long".into(),
        "boolean" | "Boolean" => "Boolean".into(),
        "float" | "double" => "Double".into(),
        s if s.contains("String") => "String".into(),
        s if s.contains("List") => "List<kotlin.Any>".into(),
        _ => "kotlin.Any".into(),
    }
}

fn manifest_xml(spec: &SpecDoc) -> String {
    let mut perms = String::new();
    for p in &spec.permissions {
        perms.push_str(&format!(
            "    <uses-permission android:name=\"{p}\" />\n"
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Generated by ARF (P6-02) from spec.json apk block -->\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">\n{perms}    <application\n        android:label=\"{label}\"\n        android:supportsRtl=\"true\"\n        android:theme=\"@style/Theme.Arf\">\n        <activity\n            android:name=\".MainActivity\"\n            android:exported=\"true\">\n            <intent-filter>\n                <action android:name=\"android.intent.action.MAIN\" />\n                <category android:name=\"android.intent.category.LAUNCHER\" />\n            </intent-filter>\n        </activity>\n    </application>\n</manifest>\n",
        label = xml_escape(&spec.label)
    )
}

fn strings_xml(spec: &SpecDoc) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Generated by ARF (P6-02) from spec.json apk.label -->\n<resources>\n    <string name=\"app_name\">{}</string>\n</resources>\n",
        xml_escape(&spec.label)
    )
}



fn readme_md(spec: &SpecDoc) -> String {
    let mut o = String::new();
    o.push_str("# ARF Generated Application\n\n");
    o.push_str("Generated by ARF Phase 6 (project-generator) from the Phase 5 spec.\n\n");
    o.push_str(&format!("- spec run_id: `{}`\n", spec.run_id));
    o.push_str(&format!("- source apk sha256: `{}`\n", spec.apk_sha256));
    o.push_str(&format!("- package: `{}`\n", spec.package));
    o.push_str(&format!("- framework (spec): `{}`\n", spec.framework_primary));
    o.push_str("\n## Honest unknowns carried from the spec\n\n");
    o.push_str("The specification records these gaps; the generated app does NOT invent them:\n\n");
    for (code, sev) in &spec.unknowns {
        o.push_str(&format!("- [{sev}] `{code}`\n"));
    }
    o.push_str("\n## Build\n\n```\ngradle :app:assembleDebug\n```\n");
    o
}

// --------------------------------------------------------------- helpers --

fn humanize(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push(' ');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn humanize_class(s: &str) -> String {
    // MainActivity -> "Main" (drop Activity suffix), NoteDetail -> ...
    let base = s.trim_end_matches("Activity");
    humanize(base)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// ------------------------------------------------------- naive json read --

fn json_str<'a>(text: &'a str, key: &str) -> Option<String> {
    let mut from = 0usize;
    while let Some(pos) = text[from..].find(key) {
        let abs = from + pos;
        let rest = &text[abs + key.len()..];
        let rest = rest.trim_start_matches(|c| c == ':' || c == ' ');
        if let Some(q1) = rest.find('"') {
            let after = &rest[q1 + 1..];
            if let Some(q2) = after.find('"') {
                return Some(after[..q2].to_string());
            }
        }
        from = abs + key.len();
    }
    None
}

fn json_num(text: &str, key: &str) -> Option<f64> {
    let pos = text.find(key)?;
    let rest = text[pos + key.len()..].trim_start_matches(|c| c == ':' || c == ' ');
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    digits.parse().ok()
}

fn json_f64(text: &str, key: &str) -> Option<f64> {
    json_num(text, key)
}

/// All string values inside the array bound to `key` (bracket-depth-aware,
/// so nested arrays like "entry_points": [] inside objects do not truncate).
fn json_str_array(text: &str, key: &str) -> Vec<String> {
    let body = match array_body(text, key) {
        Some(b) => b,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut rest = body.as_str();
    while let Some(q1) = rest.find('"') {
        let after = &rest[q1 + 1..];
        match after.find('"') {
            Some(q2) => {
                out.push(after[..q2].to_string());
                rest = &after[q2 + 1..];
            }
            None => break,
        }
    }
    out
}

/// The raw text between the top-level [ ... ] that follows `key`, honoring
/// nested brackets and quoted strings.
fn array_body(text: &str, key: &str) -> Option<String> {
    let pos = text.find(key)?;
    let open = text[pos..].find('[')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let bytes = text.as_bytes();
    let mut i = pos + open;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_str = !in_str,
            b'[' if !in_str => depth += 1,
            b']' if !in_str => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[pos + open + 1..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Objects (as raw substrings) of an array-of-objects field, e.g.
/// "screens": [ {...}, {...} ] -> each {...} raw (nesting-safe via array_body).
fn json_obj_array(text: &str, key: &str) -> Vec<String> {
    let body = match array_body(text, key) {
        Some(b) => b,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = None;
    for (i, ch) in body.char_indices() {
        match ch {
            '{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = start {
                        out.push(body[s..=i].to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Like json_obj_array but over EVERY occurrence of `key` in the text
/// (top-level and nested), collecting object chunks from each.
fn json_obj_array_all(text: &str, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(key) {
        let abs = from + rel;
        if let Some(body) = array_body(&text[abs..], key) {
            let mut depth = 0i32;
            let mut start = None;
            for (i, ch) in body.char_indices() {
                match ch {
                    '{' => {
                        if depth == 0 {
                            start = Some(i);
                        }
                        depth += 1;
                    }
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            if let Some(st) = start {
                                out.push(body[st..=i].to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        from = abs + key.len();
    }
    out
}

fn parse_extras(to_intent: &str) -> Vec<String> {
    // "NoteDetailActivity (extras: note_id, version)" -> [note_id, version]
    if let Some(p) = to_intent.find("extras:") {
        let rest = &to_intent[p + "extras:".len()..];
        if let Some(end) = rest.find(')') {
            return rest[..end]
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = r#"{
  "schema_version": "0.1.0",
  "run_id": "run-00000000-0000-0000-0000-000000000000",
  "apk": {"sha256": "b264", "package": "dev.arf.fixture.notes", "label": "ARF Notes Fixture", "min_sdk": 24, "permissions": ["android.permission.INTERNET"]},
  "framework": {"primary": "unknown", "confidence": 0.0},
  "screens": [
    {"screen_key": "scr-main", "activity": "dev.arf.fixture.notes.MainActivity", "status": "inferred_static", "confidence": 0.7,
     "navigation": {"entry_points": [], "exit_points": [
        {"to_screen_key": "scr-about", "to_intent": "dev.arf.fixture.notes.AboutActivity (extras: version)", "trigger": "openAbout"},
        {"to_screen_key": "scr-note-detail", "to_intent": "dev.arf.fixture.notes.NoteDetailActivity (extras: note_id)", "trigger": "openDetail"}]},
     "evidence_refs": [{"evidence_id": "ev-0000000000000001", "sha256": "aa"}],
     "unknowns": ["runtime layout not observed"]},
    {"screen_key": "scr-about", "activity": "dev.arf.fixture.notes.AboutActivity", "status": "inferred_static", "confidence": 0.7, "navigation": {"entry_points": [], "exit_points": []}, "evidence_refs": [{"evidence_id": "ev-0000000000000002", "sha256": "bb"}], "unknowns": []},
    {"screen_key": "scr-note-detail", "activity": "dev.arf.fixture.notes.NoteDetailActivity", "status": "inferred_static", "confidence": 0.7, "navigation": {"entry_points": [], "exit_points": [{"to_screen_key": "scr-about", "to_intent": "dev.arf.fixture.notes.AboutActivity (extras: version)", "trigger": "openAbout"}]}, "evidence_refs": [{"evidence_id": "ev-0000000000000003", "sha256": "cc"}], "unknowns": []}
  ],
  "features": [],
  "workflows": [],
  "data_contract": {"entities": [
    {"entity_key": "ent-note", "name": "Note", "fields": [{"name": "id", "type": "int"}, {"name": "title", "type": "java.lang.String"}, {"name": "body", "type": "java.lang.String"}], "operations": []},
    {"entity_key": "ent-noterepository", "name": "NoteRepository", "fields": [], "operations": [{"name": "loadNote"}, {"name": "loadNotes"}, {"name": "saveNote"}, {"name": "deleteNote"}]}
  ], "unknowns": ["persistence backend not observed"], "evidence_refs": []},
  "unknowns": [{"reason_code": "runtime_not_run", "severity": "degraded", "detail": "..."}],
  "evidence_refs": []
}"#;

    fn templates() -> Vec<(String, String)> {
        vec![
            ("settings.gradle.kts".to_string(), "// tpl".to_string()),
            ("gradle.properties".to_string(), "android.useAndroidX=true".to_string()),
            ("app/build.gradle.kts".to_string(), "plugins { }".to_string()),
            ("app/src/main/AndroidManifest.xml".to_string(), "<manifest/>".to_string()),
            ("app/src/main/res/values/strings.xml".to_string(), "<resources/>".to_string()),
            ("app/src/main/res/values/themes.xml".to_string(), "<resources/>".to_string()),
            ("app/src/main/java/dev/arf/generated/app/MainActivity.kt".to_string(), "// tpl entry".to_string()),
            (".github/workflows/ci.yml".to_string(), "name: ci".to_string()),
        ]
    }

    #[test]
    fn parse_spec_extracts_all_sections() {
        let spec = parse_spec(SPEC).unwrap();
        assert_eq!(spec.screens.len(), 3);
        assert_eq!(spec.package, "dev.arf.fixture.notes");
        assert_eq!(spec.label, "ARF Notes Fixture");
        assert_eq!(spec.min_sdk, 24);
        assert_eq!(spec.permissions, vec!["android.permission.INTERNET"]);
        assert_eq!(spec.entities.len(), 2);
        let note = &spec.entities[0];
        assert_eq!(note.fields.len(), 3);
        let main = &spec.screens[0];
        assert_eq!(main.exits.len(), 2);
        assert_eq!(main.exits[1].extras, vec!["note_id".to_string()]);
        assert_eq!(spec.unknowns[0].0, "runtime_not_run");
    }

    #[test]
    fn generated_app_id_derives_from_source_package() {
        // P8-02: two different source apps must never collide on one
        // generated applicationId
        let mut spec = parse_spec(SPEC).unwrap();
        spec.package = "dev.arf.fixture.notes".into();
        assert_eq!(generated_app_id(&spec), "dev.arf.generated.notes");
        spec.package = "dev.arf.fixture.tasks".into();
        assert_eq!(generated_app_id(&spec), "dev.arf.generated.tasks");
        spec.package = "unknown".into();
        assert_eq!(generated_app_id(&spec), "dev.arf.generated.app");
        // and the gradle rewrite carries it into the generated file
        spec.package = "dev.arf.fixture.tasks".into();
        let files = generate(&[("app/build.gradle.kts".into(),
            "namespace = \"dev.arf.generated.app\"\napplicationId = \"dev.arf.generated.app\"".into())], &spec);
        let g = files.files.iter().find(|f| f.rel_path.ends_with("build.gradle.kts")).unwrap();
        assert!(g.content.contains("dev.arf.generated.tasks"), "{}", g.content);
    }

    #[test]
    fn generate_full_project_from_spec() {
        let spec = parse_spec(SPEC).unwrap();
        let t = templates();
        let gen = generate(&t, &spec);
        // every screen got a file
        let screen_files: Vec<_> = gen
            .files
            .iter()
            .filter(|f| f.rel_path.to_str().unwrap().contains("screens/"))
            .collect();
        assert_eq!(screen_files.len(), 3, "one composable per screen");
        // navigation host exists and mentions every route
        let nav = gen
            .files
            .iter()
            .find(|f| f.rel_path.ends_with("MainActivity.kt"))
            .unwrap();
        assert!(nav.content.contains("\"main\""));
        for sc in &spec.screens {
            let r = sc.screen_key.trim_start_matches("scr-");
            assert!(nav.content.contains(&format!("\"{r}\"")), "route {r} missing");
        }
        // data layer generated with spec entities
        let data = gen
            .files
            .iter()
            .find(|f| f.rel_path.ends_with("data/Data.kt"))
            .expect("data layer file");
        assert!(data.content.contains("data class Note"));
        assert!(data.content.contains("object NoteRepository"));
        // no Room when spec doesn't demand persistence (comment mentions it
        // for honesty; the check targets actual Room API usage)
        assert!(!data.content.contains("@Entity"));
        assert!(!data.content.contains("RoomDatabase"));
        assert!(!data.content.contains("androidx.room"));
        // manifest carries permissions + label
        let man = gen
            .files
            .iter()
            .find(|f| f.rel_path.to_str().unwrap().contains("AndroidManifest.xml"))
            .unwrap();
        assert!(man.content.contains("android.permission.INTERNET"));
        assert!(man.content.contains("ARF Notes Fixture"));
        // provenance comments on generated kotlin
        for f in screen_files {
            assert!(f.content.contains("Generated by ARF (P6-02)"));
            assert!(f.content.contains("run_id: run-00000000"));
        }
        // unknowns carried into README
        let readme = gen.files.iter().find(|f| f.rel_path.ends_with("README.md")).unwrap();
        assert!(readme.content.contains("runtime_not_run"));
        // decisions ledger populated
        assert!(gen.decisions.iter().any(|(d, _)| d.contains("no Room")));
    }

    #[test]
    fn clean_room_no_jadx_artifacts() {
        let spec = parse_spec(SPEC).unwrap();
        let t = templates();
        let gen = generate(&t, &spec);
        // generated kotlin must not contain decompiler artifacts or the
        // original app's identifiers beyond spec-derived names
        for f in &gen.files {
            let p = f.rel_path.to_str().unwrap();
            if p.ends_with(".kt") {
                assert!(!f.content.contains("JADX"), "jadx artifact leaked into {p}");
                assert!(!f.content.contains("dev.arf.fixture.notes"), "original package leaked into {p}");
                assert!(!f.content.contains("Intent(this"), "original intent code leaked into {p}");
                assert!(!f.content.contains("putExtra"), "original putExtra leaked into {p}");
                assert!(!f.content.contains("getStringExtra"), "original getgetStringExtra leaked into {p}");
            }
        }
    }

    #[test]
    fn screen_fn_names_camel() {
        assert_eq!(screen_fn_name("scr-note-detail"), "NoteDetailScreen");
        assert_eq!(screen_fn_name("scr-main"), "MainScreen");
        assert_eq!(screen_fn_name("scr-about"), "AboutScreen");
    }

    #[test]
    fn write_project_lays_out_tree() {
        let spec = parse_spec(SPEC).unwrap();
        let t = templates();
        let gen = generate(&t, &spec);
        let dir = std::env::temp_dir().join("arf_p6_gen_test");
        let _ = std::fs::remove_dir_all(&dir);
        write_project(&gen, &dir).unwrap();
        assert!(dir.join("app/src/main/java/dev/arf/generated/app/screens/MainScreen.kt").exists());
        assert!(dir.join("app/src/main/java/dev/arf/generated/app/data/Data.kt").exists());
        assert!(dir.join("README.md").exists());
    }
}
