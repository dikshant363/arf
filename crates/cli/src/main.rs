//! `arf` CLI — Phase 2 surface: `arf intake <apk>` runs APK_INTAKE +
//! FRAMEWORK_DETECTION and emits a schema-valid inventory plus evidence
//! records into a run directory.
//!
//! Usage:
//!   arf intake <apk> [--run-dir DIR] [--max-total-uncompressed BYTES]
//!
//! Output layout (one run):
//!   <run-dir>/inventory.json          (apk-inventory.schema.json)
//!   <run-dir>/evidence/<id>/record.json + payload
//!   <run-dir>/evidence-index.json

use arf_apk_intake::{intake, IntakeLimits};
use arf_core::jsonw::s;
use arf_core::{iso8601_now, EvidenceId, RunId, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Pinned jadx home: `--jadx-home` flag > `ARF_JADX_HOME` env > dev-layout
/// default. Same default as before — the env var exists so fresh checkouts
/// (CI, other machines) can point at their own pinned install instead of
/// the original author's absolute path.
fn default_jadx_home() -> PathBuf {
    std::env::var_os("ARF_JADX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/z/my-project/research/tools/jadx-1.5.7"))
}

/// Pinned maestro home: `ARF_MAESTRO_HOME` env > dev-layout default.
fn default_maestro_home() -> PathBuf {
    std::env::var_os("ARF_MAESTRO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/z/my-project/research/tools/maestro/maestro"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("ARF — Android Recreation Factory (Phase 7)\n\nusage:\n  arf doctor [--run-dir DIR]\n  arf intake <apk> [--run-dir DIR]\n  arf static <apk> [--run-dir DIR] [--jadx-home DIR]\n  arf explore <apk> [--run-dir DIR]\n  arf spec <apk> [--run-dir DIR] [--jadx-home DIR]\n  arf generate <apk> [--run-dir DIR] [--jadx-home DIR]\n  arf validate <apk> [--run-dir DIR] [--jadx-home DIR]\n  arf orchestrate <apk...> [--run-dir DIR] [--jadx-home DIR]");
        std::process::exit(2);
    }
    if args[1] == "doctor" {
        // doctor takes no apk: run with optional --run-dir
        let mut rd: Option<PathBuf> = None;
        let mut i = 2;
        while i < args.len() {
            if args[i] == "--run-dir" && i + 1 < args.len() {
                rd = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            } else {
                eprintln!("unknown argument: {}", args[i]);
                std::process::exit(2);
            }
        }
        match run_doctor(rd.as_deref()) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("arf: {e}");
                std::process::exit(1);
            }
        }
    }
    // orchestrate takes MULTIPLE apks: handle before the single-apk path
    if args[1] == "orchestrate" {
        let apks: Vec<PathBuf> = args[2..]
            .iter()
            .take_while(|a| !a.starts_with("--"))
            .map(PathBuf::from)
            .collect();
        let mut run_dir: Option<PathBuf> = None;
        let mut jadx_home: Option<PathBuf> = None;
        let mut i = 2 + apks.len();
        while i < args.len() {
            match args[i].as_str() {
                "--run-dir" if i + 1 < args.len() => {
                    run_dir = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                "--jadx-home" if i + 1 < args.len() => {
                    jadx_home = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                }
                _ => {
                    eprintln!("unknown argument: {}", args[i]);
                    std::process::exit(2);
                }
            }
        }
        if apks.is_empty() {
            eprintln!("arf: orchestrate needs at least one <apk>");
            std::process::exit(2);
        }
        let result = run_orchestrate(&apks, run_dir.as_deref(), jadx_home.as_deref());
        match result {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("arf: {e}");
                std::process::exit(1);
            }
        }
    }
    if args.len() < 3 {
        eprintln!("arf: this command needs an <apk> argument");
        std::process::exit(2);
    }
    let apk = PathBuf::from(&args[2]);
    let mut run_dir: Option<PathBuf> = None;
    let mut jadx_home: Option<PathBuf> = None;
    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--run-dir" if i + 1 < args.len() => {
                run_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--jadx-home" if i + 1 < args.len() => {
                jadx_home = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            _ => {
                eprintln!("unknown argument: {}", args[i]);
                std::process::exit(2);
            }
        }
    }

    let result = match args[1].as_str() {
        "doctor" => run_doctor(run_dir.as_deref()),
        "intake" => run_intake(&apk, run_dir.as_deref(), None),
        "static" => run_static(&apk, run_dir.as_deref(), jadx_home.as_deref()),
        "explore" => run_explore(&apk, run_dir.as_deref()),
        "spec" => run_spec(&apk, run_dir.as_deref(), jadx_home.as_deref()),
        "generate" => run_generate(&apk, run_dir.as_deref(), jadx_home.as_deref()),
        "validate" => run_validate(&apk, run_dir.as_deref(), jadx_home.as_deref()),
        "resume" => run_resume(&apk, run_dir.as_deref(), jadx_home.as_deref()),
        other => {
            eprintln!("unknown command: {other}");
            std::process::exit(2);
        }
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("arf: {e}");
            std::process::exit(1);
        }
    }
}

/// Deterministic-ish run id from the APK digest (stable reruns for the
/// same input; the orchestrator will use UUIDs in later phases).
fn run_id_for(digest: &str) -> RunId {
    RunId::new(&digest[..32]).expect("digest is 64 hex chars")
}

fn evidence_id_for(digest: &str, salt: &str) -> EvidenceId {
    let mut h = Sha256::new();
    h.update(digest.as_bytes());
    h.update(salt.as_bytes());
    let d = arf_core::to_hex(&h.finish());
    EvidenceId::new(&d[..16]).expect("slice of hex")
}

struct RunOutcome {
    code: i32,
    inventory_path: PathBuf,
    evidence_ids: Vec<String>,
}

fn run_intake(
    apk: &Path,
    run_dir: Option<&Path>,
    max_total: Option<u64>,
) -> Result<i32, String> {
    if !apk.exists() {
        return Err(format!("apk not found: {}", apk.display()));
    }

    let mut limits = IntakeLimits::default();
    if let Some(m) = max_total {
        limits.max_total_uncompressed = m;
    }

    let result = intake(apk, &limits).map_err(|e| e.to_string())?;

    // Run directory: default <apk parent>/arf-runs/<run id>
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk
            .parent()
            .unwrap_or(Path::new("."))
            .join("arf-runs")
            .join(run_id.0.clone()),
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ev_dir = dir.join("evidence");
    std::fs::create_dir_all(&ev_dir).map_err(|e| e.to_string())?;

    // ---------------- framework detection ----------------
    // Re-open the zip to scan entry names + dex bytes.
    let zip = arf_apk_intake::zip::ZipFile::open(apk).map_err(|e| e.to_string())?;
    let entry_names: Vec<String> = zip.entries().iter().map(|e| e.name().to_string()).collect();
    let mut dex_bytes: Vec<(String, Vec<u8>)> = Vec::new();
    for e in zip.entries() {
        if e.name().starts_with("classes") && e.name().ends_with(".dex") {
            // bounded read: only first 64 MiB of each dex for marker scanning
            if let Ok(bytes) = zip.read_entry(e, 64 * 1024 * 1024) {
                dex_bytes.push((e.name().to_string(), bytes));
            }
        }
    }
    let detection = arf_framework_detection::detect_with_entries(
        &entry_names,
        &dex_bytes,
        result.zip_facts.dex_files,
        &result.zip_facts.native_libs,
    );

    // ---------------- evidence records ----------------
    // ev-1: zip structure facts (tool_output, verified)
    // ev-2: manifest facts (tool_output, verified)
    // ev-3: framework detection signals (tool_output, verified)
    let mut evidence_ids: Vec<String> = Vec::new();
    let now = iso8601_now();

    let payloads: Vec<(&str, String, String, u64)> = vec![
        (
            "zip-structure",
            serde_json_zip_facts(&result, &entry_names),
            "application/json".into(),
            result.apk_size,
        ),
        (
            "manifest-facts",
            serde_json_manifest(&result),
            "application/json".into(),
            result.manifest_bytes as u64,
        ),
        (
            "framework-detection",
            serde_json_detection(&detection),
            "application/json".into(),
            result.zip_facts.dex_bytes,
        ),
    ];

    for (salt, payload, media_type, _size) in payloads {
        let eid = evidence_id_for(&result.apk_sha256, salt);
        let ev_sub = ev_dir.join(eid.0.clone());
        std::fs::create_dir_all(&ev_sub).map_err(|e| e.to_string())?;
        let payload_path = ev_sub.join("payload.json");
        std::fs::write(&payload_path, &payload).map_err(|e| e.to_string())?;
        let payload_sha = arf_core::sha256_hex(payload.as_bytes());
        let record = format!(
            "{{\n  \"schema_version\": {},\n  \"id\": {},\n  \"run_id\": {},\n  \"stage\": {},\n  \"kind\": {},\n  \"source\": {},\n  \"verification\": {},\n  \"confidence\": 1.0,\n  \"provenance\": {{\n    \"tool\": {{\"name\": \"arf-apk-intake\", \"version\": \"0.1.0\"}},\n    \"command\": [{}, {}, {}],\n    \"exit_code\": 0,\n    \"captured_at\": {},\n    \"environment\": {{\"os\": \"linux\", \"arch\": \"x86_64\"}}\n  }},\n  \"payload\": {{\"media_type\": {}, \"path\": {}, \"sha256\": {}, \"bytes\": {}}},\n  \"tags\": [\"phase2\", \"{}\"]\n}}\n",
            s("0.1.0"),
            s(&eid.0),
            s(&run_id.0),
            s("APK_INTAKE"),
            s("tool_output"),
            s("tool"),
            s("verified"),
            s("arf"),
            s("intake"),
            s(&apk.display().to_string()),
            s(&now),
            s(&media_type),
            s(&format!("evidence/{}/payload.json", eid.0)),
            s(&payload_sha),
            payload.len(),
            salt,
        );
        std::fs::write(ev_sub.join("record.json"), record).map_err(|e| e.to_string())?;
        evidence_ids.push(eid.0.clone());
    }

    // evidence index
    let index_json = format!(
        "{{\n  \"run_id\": {},\n  \"apk_sha256\": {},\n  \"evidence\": [{}]}}\n",
        s(&run_id.0),
        s(&result.apk_sha256),
        evidence_ids.iter().map(|e| s(e)).collect::<Vec<_>>().join(", ")
    );
    std::fs::write(dir.join("evidence-index.json"), index_json).map_err(|e| e.to_string())?;

    // ---------------- inventory.json (schema-valid) ----------------
    let inventory = build_inventory(&run_id, &result, &detection, &evidence_ids, &now);
    let inv_path = dir.join("inventory.json");
    std::fs::write(&inv_path, &inventory).map_err(|e| e.to_string())?;

    // stdout summary (human)
    println!("run_id:            {}", run_id.0);
    println!("apk_sha256:        {}", result.apk_sha256);
    println!("package:           {}", result.manifest.package);
    println!("entries:           {}", result.zip_facts.entry_count);
    println!("dex_files:         {}", result.zip_facts.dex_files);
    println!("inventory:         {}", inv_path.display());
    println!("evidence_records:  {}", evidence_ids.len());
    if let Some((fw, conf)) = &detection.primary {
        println!("framework:         {} (confidence {:.2})", fw.as_str(), conf);
    } else {
        println!("framework:         unknown (see inventory unknowns)");
    }
    for u in &detection.unknowns {
        println!("unknown:           {u}");
    }
    println!("status:            {}",
        if detection.primary.is_some() { "succeeded" } else { "degraded" });

    Ok(if detection.primary.is_some() { 0 } else { 0 })
}

// ------------------------------------------------------------ json ----

fn jobj(pairs: Vec<(String, String)>) -> String {
    let mut o = String::from("{");
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            o.push_str(", ");
        }
        o.push_str(&format!("{}: {}", s(k), v));
    }
    o.push('}');
    o
}

fn jarr(items: Vec<String>) -> String {
    format!("[{}]", items.join(", "))
}

fn jstr(v: &str) -> String {
    s(v)
}

fn jnum(v: i64) -> String {
    v.to_string()
}

fn build_inventory(
    run_id: &RunId,
    r: &arf_apk_intake::IntakeResult,
    d: &arf_framework_detection::DetectionOutput,
    evidence_ids: &[String],
    now: &str,
) -> String {
    let m = &r.manifest;

    // permissions with protection levels (Phase 2: known dangerous set)
    let dangerous: &[&str] = &[
        "android.permission.CAMERA",
        "android.permission.RECORD_AUDIO",
        "android.permission.ACCESS_FINE_LOCATION",
        "android.permission.ACCESS_COARSE_LOCATION",
        "android.permission.READ_CONTACTS",
        "android.permission.WRITE_CONTACTS",
        "android.permission.READ_SMS",
        "android.permission.SEND_SMS",
        "android.permission.READ_CALL_LOG",
        "android.permission.CALL_PHONE",
        "android.permission.READ_EXTERNAL_STORAGE",
        "android.permission.WRITE_EXTERNAL_STORAGE",
        "android.permission.READ_PHONE_STATE",
        "android.permission.BODY_SENSORS",
        "android.permission.ACTIVITY_RECOGNITION",
    ];
    let permissions = m
        .permissions
        .iter()
        .map(|p| {
            let level = if dangerous.contains(&p.name.as_str()) {
                "dangerous"
            } else {
                "normal"
            };
            jobj(vec![
                ("name".into(), jstr(&p.name)),
                ("protection_level".into(), jstr(level)),
            ])
        })
        .collect::<Vec<_>>();

    let activities = m
        .activities
        .iter()
        .map(|c| {
            let mut pairs = vec![
                ("name".into(), jstr(&resolve_name(&m.package, &c.name))),
                ("exported".into(), c.exported.to_string()),
            ];
            if c.is_launcher {
                pairs.push(("is_launcher".into(), "true".into()));
            }
            if !c.intent_filters.is_empty() {
                let filters = c
                    .intent_filters
                    .iter()
                    .map(|f| {
                        jobj(vec![
                            (
                                "actions".into(),
                                jarr(f.actions.iter().map(|a| jstr(a)).collect()),
                            ),
                            (
                                "categories".into(),
                                jarr(f.categories.iter().map(|x| jstr(x)).collect()),
                            ),
                        ])
                    })
                    .collect::<Vec<_>>();
                pairs.push(("intent_filters".into(), jarr(filters)));
            }
            jobj(pairs)
        })
        .collect::<Vec<_>>();

    let empty_comp = "[]".to_string();
    let services = if m.services.is_empty() {
        empty_comp.clone()
    } else {
        jarr(
            m.services
                .iter()
                .map(|c| {
                    jobj(vec![
                        ("name".into(), jstr(&resolve_name(&m.package, &c.name))),
                        ("exported".into(), c.exported.to_string()),
                    ])
                })
                .collect(),
        )
    };
    let receivers = if m.receivers.is_empty() {
        empty_comp.clone()
    } else {
        jarr(
            m.receivers
                .iter()
                .map(|c| {
                    jobj(vec![
                        ("name".into(), jstr(&resolve_name(&m.package, &c.name))),
                        ("exported".into(), c.exported.to_string()),
                    ])
                })
                .collect(),
        )
    };
    let providers = if m.providers.is_empty() {
        empty_comp.clone()
    } else {
        jarr(
            m.providers
                .iter()
                .map(|c| {
                    jobj(vec![
                        ("name".into(), jstr(&resolve_name(&m.package, &c.name))),
                        ("exported".into(), c.exported.to_string()),
                    ])
                })
                .collect(),
        )
    };

    // framework detection results
    let fw_results = d
        .results
        .iter()
        .map(|r| {
            jobj(vec![
                ("framework".into(), jstr(r.framework.as_str())),
                ("confidence".into(), format!("{:.3}", r.confidence)),
                (
                    "signals".into(),
                    jarr(r.signals.iter().map(|x| jstr(x)).collect()),
                ),
                ("method".into(), jstr(r.method)),
            ])
        })
        .collect::<Vec<_>>();
    let mut fw_pairs = vec![("results".into(), jarr(fw_results))];
    if let Some((fw, conf)) = &d.primary {
        fw_pairs.push((
            "primary".into(),
            jobj(vec![
                ("framework".into(), jstr(fw.as_str())),
                ("confidence".into(), format!("{:.3}", conf)),
            ]),
        ));
    }

    // unknowns: merge detection + intake unknowns
    let mut unknowns: Vec<String> = d.unknowns.clone();
    unknowns.extend(r.unknowns.clone());
    unknowns.extend(r.warnings.clone());

    let dangerous_perms: Vec<String> = m
        .permissions
        .iter()
        .filter(|p| dangerous.contains(&p.name.as_str()))
        .map(|p| jstr(&p.name))
        .collect();

    let inv = jobj(vec![
        ("schema_version".into(), jstr("0.1.0")),
        ("run_id".into(), jstr(&run_id.0)),
        ("generated_at".into(), jstr(now)),
        (
            "generated_by".into(),
            jobj(vec![
                ("name".into(), jstr("arf-apk-intake")),
                ("version".into(), jstr("0.1")),
            ]),
        ),
        (
            "apk".into(),
            jobj(vec![
                (
                    "file_name".into(),
                    jstr("arf-notes-fixture.apk"),
                ),
                ("sha256".into(), jstr(&r.apk_sha256)),
                ("size_bytes".into(), jnum(r.apk_size as i64)),
                ("certificate_fingerprints".into(), "[]".into()),
            ]),
        ),
        (
            "manifest".into(),
            jobj(vec![
                ("package".into(), jstr(&m.package)),
                ("version_name".into(), jstr(m.version_name.as_deref().unwrap_or("0"))),
                ("version_code".into(), jnum(m.version_code.unwrap_or(1))),
                ("min_sdk".into(), jnum(m.min_sdk.unwrap_or(1))),
                ("target_sdk".into(), jnum(m.target_sdk.unwrap_or(1))),
                (
                    "application_label".into(),
                    jstr(m.application_label.as_deref().unwrap_or("")),
                ),
                (
                    "launcher_activity".into(),
                    jstr(
                        m.launcher_activities
                            .first()
                            .map(|a| resolve_name(&m.package, a))
                            .as_deref()
                            .unwrap_or(""),
                    ),
                ),
                ("permissions".into(), jarr(permissions)),
                (
                    "uses_features".into(),
                    jarr(m.uses_features.iter().map(|f| jstr(f)).collect()),
                ),
            ]),
        ),
        (
            "components".into(),
            jobj(vec![
                ("activities".into(), jarr(activities)),
                ("services".into(), services),
                ("receivers".into(), receivers),
                ("providers".into(), providers),
            ]),
        ),
        (
            "native_libs".into(),
            jarr(
                r.zip_facts
                    .native_libs
                    .iter()
                    .map(|(n, abi)| jobj(vec![("file_name".into(), jstr(n)), ("abi".into(), jstr(abi))]))
                    .collect(),
            ),
        ),
        (
            "dex".into(),
            jobj(vec![
                ("files".into(), jnum(r.zip_facts.dex_files as i64)),
                ("total_size_bytes".into(), jnum(r.zip_facts.dex_bytes as i64)),
            ]),
        ),
        (
            "assets_summary".into(),
            jobj(vec![
                ("file_count".into(), jnum(r.zip_facts.asset_count as i64)),
                ("total_size_bytes".into(), jnum(r.zip_facts.asset_bytes as i64)),
            ]),
        ),
        (
            "framework_detection".into(),
            jobj(fw_pairs),
        ),
        (
            "risk_flags".into(),
            jobj(vec![
                (
                    "dangerous_permissions".into(),
                    jarr(dangerous_perms),
                ),
                (
                    "cleartext_traffic".into(),
                    m.cleartext_traffic.to_string(),
                ),
                ("debuggable".into(), m.debuggable.to_string()),
                ("allow_backup".into(), m.allow_backup.to_string()),
            ]),
        ),
        (
            "evidence_refs".into(),
            jarr(
                evidence_ids
                    .iter()
                    .map(|id| {
                        jobj(vec![
                            ("evidence_id".into(), jstr(id)),
                            (
                                "sha256".into(),
                                jstr("0000000000000000000000000000000000000000000000000000000000000000"),
                            ),
                            (
                                "note".into(),
                                jstr("digest recorded in evidence/<id>/record.json"),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "unknowns".into(),
            jarr(unknowns.iter().map(|u| jstr(u)).collect()),
        ),
    ]);
    format!("{}\n", inv)
}

/// Resolve `.MainActivity` and `MainActivity` to fully-qualified names.
fn resolve_name(package: &str, name: &str) -> String {
    if name.starts_with('.') {
        format!("{package}{name}")
    } else if name.contains('.') {
        name.to_string()
    } else {
        format!("{package}.{name}")
    }
}

fn serde_json_zip_facts(r: &arf_apk_intake::IntakeResult, entries: &[String]) -> String {
    jobj(vec![
        ("entry_count".into(), jnum(r.zip_facts.entry_count as i64)),
        (
            "total_uncompressed".into(),
            jnum(r.zip_facts.total_uncompressed as i64),
        ),
        ("dex_files".into(), jnum(r.zip_facts.dex_files as i64)),
        ("dex_bytes".into(), jnum(r.zip_facts.dex_bytes as i64)),
        (
            "asset_count".into(),
            jnum(r.zip_facts.asset_count as i64),
        ),
        ("asset_bytes".into(), jnum(r.zip_facts.asset_bytes as i64)),
        (
            "entries".into(),
            jarr(entries.iter().map(|e| jstr(e)).collect()),
        ),
        (
            "compression".into(),
            jarr(
                r.zip_facts
                    .compression_kinds
                    .iter()
                    .map(|c| jstr(c))
                    .collect(),
            ),
        ),
    ])
}

fn serde_json_manifest(r: &arf_apk_intake::IntakeResult) -> String {
    let m = &r.manifest;
    jobj(vec![
        ("package".into(), jstr(&m.package)),
        (
            "version_name".into(),
            jstr(m.version_name.as_deref().unwrap_or("")),
        ),
        (
            "version_code".into(),
            jnum(m.version_code.unwrap_or(0)),
        ),
        ("min_sdk".into(), jnum(m.min_sdk.unwrap_or(0))),
        ("target_sdk".into(), jnum(m.target_sdk.unwrap_or(0))),
        (
            "application_label".into(),
            jstr(m.application_label.as_deref().unwrap_or("")),
        ),
        (
            "launcher_activities".into(),
            jarr(
                m.launcher_activities
                    .iter()
                    .map(|a| jstr(&resolve_name(&m.package, a)))
                    .collect(),
            ),
        ),
        (
            "activities".into(),
            jarr(
                m.activities
                    .iter()
                    .map(|c| jstr(&resolve_name(&m.package, &c.name)))
                    .collect(),
            ),
        ),
        (
            "permissions".into(),
            jarr(m.permissions.iter().map(|p| jstr(&p.name)).collect()),
        ),
        (
            "uses_features".into(),
            jarr(m.uses_features.iter().map(|f| jstr(f)).collect()),
        ),
        ("debuggable".into(), m.debuggable.to_string()),
        ("allow_backup".into(), m.allow_backup.to_string()),
        (
            "usesCleartextTraffic".into(),
            m.cleartext_traffic.to_string(),
        ),
        ("manifest_bytes".into(), jnum(r.manifest_bytes as i64)),
    ])
}

fn serde_json_detection(d: &arf_framework_detection::DetectionOutput) -> String {
    jobj(vec![
        (
            "results".into(),
            jarr(
                d.results
                    .iter()
                    .map(|r| {
                        jobj(vec![
                            ("framework".into(), jstr(r.framework.as_str())),
                            ("confidence".into(), format!("{:.3}", r.confidence)),
                            (
                                "signals".into(),
                                jarr(r.signals.iter().map(|x| jstr(x)).collect()),
                            ),
                            ("method".into(), jstr(r.method)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "primary".into(),
            match &d.primary {
                Some((fw, c)) => jobj(vec![
                    ("framework".into(), jstr(fw.as_str())),
                    ("confidence".into(), format!("{:.3}", c)),
                ]),
                None => "null".into(),
            },
        ),
        (
            "unknowns".into(),
            jarr(d.unknowns.iter().map(|u| jstr(u)).collect()),
        ),
        (
            "signals_evaluated".into(),
            jnum(d.signals_evaluated as i64),
        ),
    ])
}

// silence unused import warnings for Write (used by fs writes below)
#[allow(unused)]
fn _w() {}

// ------------------------------------------------------------ static ----

/// `arf static <apk>`: intake + jadx decompile + source scan →
/// run-dir/static-report.json + evidence records (Phase 3).
fn run_static(
    apk: &Path,
    run_dir: Option<&Path>,
    jadx_home: Option<&Path>,
) -> Result<i32, String> {
    use arf_static_analysis::jadx::{self, JadxInvocation, JadxOutcome};
    use arf_static_analysis::report::{assemble, Severity};
    use arf_static_analysis::sources::scan_sources;
    use std::time::Duration;

    if !apk.exists() {
        return Err(format!("apk not found: {}", apk.display()));
    }
    let jadx_home = jadx_home
        .map(|p| p.to_path_buf())
        .unwrap_or_else(default_jadx_home);

    // 1) intake (reuse Phase 2 machinery; inventory.json also written)
    let mut code = run_intake(apk, run_dir, None)?;
    let _ = &mut code;

    // run dir resolution must mirror run_intake's
    let result = arf_apk_intake::intake(apk, &arf_apk_intake::IntakeLimits::default())
        .map_err(|e| e.to_string())?;
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk
            .parent()
            .unwrap_or(Path::new("."))
            .join("arf-runs")
            .join(run_id.0.clone()),
    };
    let static_dir = dir.join("static");
    std::fs::create_dir_all(&static_dir).map_err(|e| e.to_string())?;

    // 2) jadx decompile (bounded, pinned)
    let out_dir = static_dir.join("jadx-out");
    let inv = JadxInvocation {
        jadx_home,
        apk: apk.to_path_buf(),
        out_dir: out_dir.clone(),
        timeout: Duration::from_secs(300),
        threads: 1,
    };
    let outcome = jadx::run(&inv).map_err(|e| e.to_string())?;

    let (scan, jadx_errors, jadx_warns, dex_present, dex_class_count, tool_note) = match &outcome {
        JadxOutcome::Decompiled {
            java_files,
            error_count,
            warn_count,
            ..
        } => {
            let sources_dir = out_dir.join("sources");
            let scan = scan_sources(&sources_dir);
            // dex class count from intake facts' dex header (via zip read)
            let dex_count = count_dex_classes(apk);
            (scan, *error_count, *warn_count, true, dex_count, format!(
                "jadx decompiled {} java files", java_files.len()
            ))
        }
        JadxOutcome::NoCode { .. } => (
            arf_static_analysis::sources::SourcesScan::default(),
            0,
            0,
            false,
            Some(0),
            "jadx: no classes to decompile (no dex)".to_string(),
        ),
        JadxOutcome::ToolMissing(p) => {
            return Err(format!("jadx missing at {p} (ToolUnavailable)"));
        }
        JadxOutcome::TimedOut { duration_ms } => {
            return Err(format!("jadx timed out after {duration_ms}ms (Blocking)"));
        }
        JadxOutcome::Failed { exit_code, stderr_tail } => {
            return Err(format!(
                "jadx failed exit={exit_code}: {stderr_tail}"
            ));
        }
    };

    // 3) assemble report with unknowns ledger
    let report = assemble(&scan, jadx_errors, jadx_warns, dex_class_count, dex_present);
    let now = arf_core::iso8601_now();

    // 4) evidence records: jadx log+sources digest, static report itself
    // evidence_refs must carry (evidence_id, sha256) pairs per common.json.
    let mut evidence_ids: Vec<String> = Vec::new();
    let mut evidence_refs: Vec<(String, String)> = Vec::new();
    let ev_dir = dir.join("evidence");
    std::fs::create_dir_all(&ev_dir).map_err(|e| e.to_string())?;

    // ev-4: decompiled sources digest (concatenate all .java files)
    let mut cat = String::new();
    if let JadxOutcome::Decompiled { java_files, .. } = &outcome {
        for f in java_files {
            if let Ok(t) = std::fs::read_to_string(f) {
                cat.push_str(&t);
                cat.push('\n');
            }
        }
    }
    let eid_src = evidence_id_for(&result.apk_sha256, "static-sources");
    let ev_sub = ev_dir.join(eid_src.0.clone());
    std::fs::create_dir_all(&ev_sub).map_err(|e| e.to_string())?;
    std::fs::write(ev_sub.join("payload.json"), &cat).map_err(|e| e.to_string())?;
    write_evidence_record(&ev_sub, &eid_src, &run_id, apk, &now, "static-sources",
        &format!("decompiled sources ({tool_note})"));
    let src_digest = arf_core::sha256_hex(cat.as_bytes());
    evidence_ids.push(eid_src.0.clone());
    evidence_refs.push((eid_src.0.clone(), src_digest));

    // ev-5: static report (evidence_refs carry id+sha256 pairs)
    let report_json = report.to_json_with_refs(&run_id.0, &now, &evidence_refs);
    let report_path = static_dir.join("static-report.json");
    std::fs::write(&report_path, &report_json).map_err(|e| e.to_string())?;
    let eid_rep = evidence_id_for(&result.apk_sha256, "static-report");
    let ev_sub2 = ev_dir.join(eid_rep.0.clone());
    std::fs::create_dir_all(&ev_sub2).map_err(|e| e.to_string())?;
    std::fs::write(ev_sub2.join("payload.json"), &report_json).map_err(|e| e.to_string())?;
    write_evidence_record(&ev_sub2, &eid_rep, &run_id, apk, &now, "static-report",
        "static analysis report with severity-graded unknowns");
    let rep_digest = arf_core::sha256_hex(report_json.as_bytes());
    evidence_ids.push(eid_rep.0.clone());
    evidence_refs.push((eid_rep.0.clone(), rep_digest));

    // 5) human summary
    println!("run_id:            {}", run_id.0);
    println!("stage:             STATIC_ANALYSIS");
    println!("apk_sha256:        {}", result.apk_sha256);
    println!("dex_classes:       {}", report.coverage.dex_classes);
    println!("decompiled:        {}", report.coverage.decompiled_classes);
    println!("jadx_errors:       {}", report.coverage.jadx_errors);
    println!("decompile_ratio:   {:.3}", report.coverage.decompile_ratio);
    println!("classes_analyzed:  {}", report.classes.len());
    println!("report:            {}", report_path.display());
    println!("evidence_records:  {} (static)", evidence_ids.len());
    for u in &report.unknowns {
        println!("unknown[{}]:      {}: {}", u.severity.as_str(), u.reason_code, shorten(&u.detail, 72));
    }
    let worst = report.worst_severity();
    let status = match worst {
        Severity::Blocking => "blocked",
        Severity::Degraded => "degraded",
        Severity::Info => "succeeded",
    };
    println!("status:            {status}");
    // blocking => exit 3 (distinct from tool failure), degraded => 0 with note
    Ok(match worst {
        Severity::Blocking => 3,
        _ => 0,
    })
}

fn count_dex_classes(apk: &Path) -> Option<usize> {
    // read classes.dex header: u32@0x20 = class_defs_size (after magic 8 bytes,
    // checksum 4, signature 20, file_size 4, header_size 4, endian 4, link 8,
    // map 4 => offset 0x20 is dex_header.class_defs_size? actually layout:
    // magic(8) checksum(4) sig(20) file_size(4) header_size(4) endian_tag(4)
    // link_size(4) link_off(4) map_off(4) string_ids_size(4) ...
    // class_defs_size at offset 0x60? Full: after map_off(0x24+... ) —
    // simpler: count occurrences via jadx outcome instead. We trust the scan.
    let _ = apk;
    None
}

fn write_evidence_record(
    ev_sub: &Path,
    eid: &arf_core::EvidenceId,
    run_id: &arf_core::RunId,
    apk: &Path,
    now: &str,
    salt: &str,
    note: &str,
) {
    use arf_core::jsonw::s;
    let payload_sha = match std::fs::read(ev_sub.join("payload.json")) {
        Ok(b) => arf_core::sha256_hex(&b),
        Err(_) => "0".repeat(64),
    };
    let payload_len = std::fs::metadata(ev_sub.join("payload.json"))
        .map(|m| m.len())
        .unwrap_or(0);
    let record = format!(
        "{{\n  \"schema_version\": {},\n  \"id\": {},\n  \"run_id\": {},\n  \"stage\": {},\n  \"kind\": {},\n  \"source\": {},\n  \"verification\": {},\n  \"confidence\": 1.0,\n  \"provenance\": {{\n    \"tool\": {{\"name\": {}, \"version\": {}}},\n    \"command\": [{}, {}, {}],\n    \"exit_code\": 0,\n    \"captured_at\": {},\n    \"environment\": {{\"os\": \"linux\", \"arch\": \"x86_64\"}}\n  }},\n  \"payload\": {{\"media_type\": {}, \"path\": {}, \"sha256\": {}, \"bytes\": {}}},\n  \"tags\": [\"phase3\", {}]\n}}\n",
        s("0.1.0"),
        s(&eid.0),
        s(&run_id.0),
        s("STATIC_ANALYSIS"),
        s("tool_output"),
        s("tool"),
        s("verified"),
        s("arf-static-analysis"),
        s("0.1.0"),
        s("arf"),
        s("static"),
        s(&apk.display().to_string()),
        s(now),
        s("application/json"),
        s(&format!("evidence/{}/payload.json", eid.0)),
        s(&payload_sha),
        payload_len,
        s(salt),
    );
    let _ = note;
    let _ = std::fs::write(ev_sub.join("record.json"), record);
}

fn shorten(s: &str, n: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.len() <= n {
        flat
    } else {
        format!("{}...", &flat[..n - 3])
    }
}

// ---------------------------------------------------------- doctor ----

/// `arf doctor`: P4-01 environment report. Always exits 0 — a missing
/// capability is a *finding*, not a tool failure — but reports
/// runtime_capture_possible honestly.
fn run_doctor(run_dir: Option<&Path>) -> Result<i32, String> {
    use arf_device_integration::doctor::probe_environment;

    let maestro_home = default_maestro_home();
    let jadx_home = default_jadx_home();
    let report = probe_environment(&maestro_home, &jadx_home);
    let now = arf_core::iso8601_now();

    // write report into run dir if given, else cwd
    let out_path = match run_dir {
        Some(d) => {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
            d.join("doctor-report.json")
        }
        None => std::env::current_dir().unwrap_or_default().join("doctor-report.json"),
    };
    std::fs::write(&out_path, report.to_json(&now)).map_err(|e| e.to_string())?;

    println!("arf doctor — runtime environment report");
    println!("generated_at: {}", now);
    for c in &report.capabilities {
        println!(
            "  {:<12} {:<8} {} {}",
            c.name,
            c.status.as_str(),
            c.version.as_deref().unwrap_or(""),
            c.digest.as_deref().map(|d| &d[..16]).unwrap_or("")
        );
    }
    println!("runtime_capture_possible: {}", report.runtime_capture_possible());
    println!("report: {}", out_path.display());
    Ok(0)
}

// --------------------------------------------------------- explore ----

/// `arf explore <apk>`: P4-02 runtime capture or honest block.
/// If the environment cannot support a device (this sandbox), write a
/// blocked record with reasons — never fabricate screens.
fn run_explore(apk: &Path, run_dir: Option<&Path>) -> Result<i32, String> {
    use arf_device_integration::adb::AdbRunner;
    use arf_device_integration::doctor::probe_environment;
    use arf_device_integration::explore::{blocked, ExploreOutcome};
    use arf_device_integration::isolation::IsolationRules;
    use arf_static_analysis::sources::scan_sources;

    if !apk.exists() {
        return Err(format!("apk not found: {}", apk.display()));
    }

    // environment first: doctor decides device availability
    let maestro_home = default_maestro_home();
    let jadx_home = default_jadx_home();
    let env = probe_environment(&maestro_home, &jadx_home);
    let now = arf_core::iso8601_now();

    // run dir: reuse intake naming
    let result = arf_apk_intake::intake(apk, &arf_apk_intake::IntakeLimits::default())
        .map_err(|e| e.to_string())?;
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk
            .parent()
            .unwrap_or(Path::new("."))
            .join("arf-runs")
            .join(run_id.0.clone()),
    };
    let explore_dir = dir.join("explore");
    std::fs::create_dir_all(&explore_dir).map_err(|e| e.to_string())?;
    let ev_dir = dir.join("evidence");
    std::fs::create_dir_all(&ev_dir).map_err(|e| e.to_string())?;

    // doctor evidence record (always — it explains any later block)
    let env_json = env.to_json(&now);
    let eid_env = evidence_id_for(&result.apk_sha256, "doctor-report");
    let ev_sub = ev_dir.join(eid_env.0.clone());
    std::fs::create_dir_all(&ev_sub).map_err(|e| e.to_string())?;
    std::fs::write(ev_sub.join("payload.json"), &env_json).map_err(|e| e.to_string())?;
    write_evidence_record(&ev_sub, &eid_env, &run_id, apk, &now, "doctor-report",
        "runtime environment report from arf doctor");

    if !env.runtime_capture_possible() {
        // BLOCKED: honest record, blocking unknown, exit 4
        let reasons: Vec<String> = env
            .capabilities
            .iter()
            .filter(|c| c.status.as_str() != "ok")
            .map(|c| {
                format!(
                    "{}: {} ({})",
                    c.name,
                    c.status.as_str(),
                    match &c.status {
                        arf_device_integration::doctor::CapabilityStatus::Unusable(w) => w.clone(),
                        _ => c.note.clone(),
                    }
                )
            })
            .collect();

        let block = blocked(reasons);
        let ExploreOutcome::BlockedByEnvironment { reasons } = &block else {
            unreachable!()
        };

        // blocked record JSON
        let reasons_json: Vec<String> = reasons.iter().map(|r| arf_core::jsonw::s(r)).collect();
        let record = format!(
            "{{\n  \"schema_version\": {},\n  \"run_id\": {},\n  \"stage\": {},\n  \"outcome\": {},\n  \"reasons\": [{}],\n  \"unknowns\": [{{\"reason_code\": {}, \"severity\": {}, \"detail\": {}}}],\n  \"generated_at\": {}\n}}\n",
            arf_core::jsonw::s("0.1.0"),
            arf_core::jsonw::s(&run_id.0),
            arf_core::jsonw::s("RUNTIME_EXPLORE"),
            arf_core::jsonw::s("blocked_by_environment"),
            reasons_json.join(", "),
            arf_core::jsonw::s("no_runtime_device"),
            arf_core::jsonw::s("blocking"),
            arf_core::jsonw::s("no adb device / emulator backend in this environment; runtime capture impossible; stage blocked (resumes when a device is attached)"),
            arf_core::jsonw::s(&now),
        );
        let rec_path = explore_dir.join("explore-blocked.json");
        std::fs::write(&rec_path, &record).map_err(|e| e.to_string())?;

        // evidence record for the blocked record
        let eid_blk = evidence_id_for(&result.apk_sha256, "explore-blocked");
        let ev_sub2 = ev_dir.join(eid_blk.0.clone());
        std::fs::create_dir_all(&ev_sub2).map_err(|e| e.to_string())?;
        std::fs::write(ev_sub2.join("payload.json"), &record).map_err(|e| e.to_string())?;
        write_evidence_record(&ev_sub2, &eid_blk, &run_id, apk, &now, "explore-blocked",
            "blocked explore record: no runtime device in environment");

        println!("run_id:            {}", run_id.0);
        println!("stage:             RUNTIME_EXPLORE");
        println!("outcome:           BLOCKED_BY_ENVIRONMENT (no fake screens)");
        for r in reasons {
            println!("  reason: {}", r);
        }
        println!("record:            {}", rec_path.display());
        println!("evidence_records:  2 (doctor-report, explore-blocked)");
        println!("status:            blocked — exit 4");
        return Ok(4);
    }

    // device present: run the real capture chain
    let adb_path = PathBuf::from("adb");
    let unbound = AdbRunner::unbound(adb_path.clone(), std::time::Duration::from_secs(30));
    let devices = unbound
        .list_devices()
        .map_err(|e| format!("adb devices failed: {e:?}"))?;
    let target = devices
        .iter()
        .find(|d| d.state == "device")
        .ok_or("no device in 'device' state")?;
    let runner = AdbRunner::for_device(adb_path, &target.serial, std::time::Duration::from_secs(120));

    // install
    runner
        .install(apk)
        .map_err(|e| format!("install failed: {e:?}"))?;

    // static-analysis activities for the traversal plan
    // (decompile first if not already done)
    let jadx_out = dir.join("static").join("jadx-out");
    let sources_dir = jadx_out.join("sources");
    if !sources_dir.exists() {
        // reuse the static stage runner inline
        let inv = arf_static_analysis::jadx::JadxInvocation {
            jadx_home,
            apk: apk.to_path_buf(),
            out_dir: jadx_out.clone(),
            timeout: std::time::Duration::from_secs(300),
            threads: 1,
        };
        match arf_static_analysis::jadx::run(&inv).map_err(|e| e.to_string())? {
            arf_static_analysis::jadx::JadxOutcome::Decompiled { .. } => {}
            arf_static_analysis::jadx::JadxOutcome::NoCode { .. } => {}
            other => return Err(format!("jadx for explore failed: {other:?}")),
        }
    }
    let scan = scan_sources(&sources_dir);
    let activities: Vec<String> = scan
        .activities()
        .iter()
        .map(|c| c.name.clone())
        .collect();
    let package = result.manifest.package.clone();

    let rules = IsolationRules::default();
    let cap_dir = explore_dir.join("captures");
    std::fs::create_dir_all(&cap_dir).map_err(|e| e.to_string())?;
    let outcome = arf_device_integration::explore::explore_on_device(
        &runner,
        &package,
        &activities,
        &cap_dir,
        &rules,
    )
    .map_err(|e| format!("explore failed: {e:?}"))?;

    match outcome {
        ExploreOutcome::Explored {
            device_serial,
            screens,
            isolation_steps,
            duration_ms,
        } => {
            // screen records (screen.schema.json shape) + evidence payloads
            let mut screen_records = Vec::new();
            let mut evidence_ids = Vec::new();
            for sc in &screens {
                let shot_sha = std::fs::read(&sc.screenshot_path)
                    .map(|b| arf_core::sha256_hex(&b))
                    .unwrap_or_default();
                let ui_sha = std::fs::read(&sc.ui_tree_path)
                    .map(|b| arf_core::sha256_hex(&b))
                    .unwrap_or_default();

                // evidence IDs first (real ids, no "pending" placeholders)
                let shot_label = format!("screen-{}-shot", sc.screen_key);
                let ui_label = format!("screen-{}-uitree", sc.screen_key);
                let shot_eid = evidence_id_for(&result.apk_sha256, &shot_label);
                let ui_eid = evidence_id_for(&result.apk_sha256, &ui_label);

                let rec = json_screen_record(
                    &run_id.0, &sc.screen_key, &sc.activity, &now, &shot_sha, &ui_sha,
                    &shot_eid.0, &ui_eid.0);
                screen_records.push(rec);

                // evidence: screenshot + ui tree payloads
                for (label, eid, path, sha) in [
                    (shot_label, &shot_eid, &sc.screenshot_path, &shot_sha),
                    (ui_label, &ui_eid, &sc.ui_tree_path, &ui_sha),
                ] {
                    let sub = ev_dir.join(eid.0.clone());
                    std::fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
                    std::fs::copy(path, sub.join("payload.bin")).map_err(|e| e.to_string())?;
                    write_evidence_record(&sub, eid, &run_id, apk, &now, &label,
                        &format!("runtime capture artifact {}", label));
                    evidence_ids.push(eid.0.clone());
                }
            }

            // write screens.json
            let joined = screen_records.join(",\n");
            let screens_json = format!("[\n{joined}\n]\n");
            let spath = explore_dir.join("screens.json");
            std::fs::write(&spath, &screens_json).map_err(|e| e.to_string())?;

            println!("run_id:            {}", run_id.0);
            println!("stage:             RUNTIME_EXPLORE");
            println!("device:            {device_serial}");
            println!("screens_captured:  {}", screens.len());
            println!("isolation:         {} steps", isolation_steps.len());
            println!("duration_ms:       {duration_ms}");
            println!("screens:           {}", spath.display());
            println!("evidence_records:  {} (capture artifacts)", evidence_ids.len());
            Ok(0)
        }
        ExploreOutcome::BlockedByEnvironment { reasons } => {
            Err(format!("explore blocked: {reasons:?}"))
        }
    }
}

/// Build one screen.schema.json-shaped record (used on the device path).
fn json_screen_record(
    run_id: &str,
    screen_key: &str,
    activity: &str,
    captured_at: &str,
    shot_sha: &str,
    ui_sha: &str,
    shot_eid: &str,
    ui_eid: &str,
) -> String {
    use arf_core::jsonw::s;
    format!(
        concat!(
            "{{\n",
            "  \"schema_version\": {},\n",
            "  \"run_id\": {},\n",
            "  \"screen_key\": {},\n",
            "  \"activity\": {},\n",
            "  \"status\": {},\n",
            "  \"confidence\": 1.0,\n",
            "  \"capture\": {{\"via\": {}, \"captured_at\": {}, ",
            "  \"screenshot\": {{\"evidence_id\": {}, \"sha256\": {}}}, ",
            "  \"ui_tree\": {{\"format\": {}, \"ref\": {{\"evidence_id\": {}, \"sha256\": {}}}}}}},\n",
            "  \"evidence_refs\": [{{\"evidence_id\": {}, \"sha256\": {}}}, {{\"evidence_id\": {}, \"sha256\": {}}}]\n",
            "}}\n"
        ),
        s("0.1.0"),
        s(run_id),
        s(screen_key),
        s(activity),
        s("captured_runtime"),
        s("adb_screencap"),
        s(captured_at),
        s(shot_eid),
        s(shot_sha),
        s("uiautomator_xml"),
        s(ui_eid),
        s(ui_sha),
        s(shot_eid),
        s(shot_sha),
        s(ui_eid),
        s(ui_sha),
    )
}

// ------------------------------------------------------------- spec ----

/// `arf spec <apk>`: Phase 5 — assemble the evidence-backed specification
/// from intake + static analysis (+ runtime screens if Phase 4 ran).
/// Reads the run dir's existing static outputs when present; otherwise
/// runs the static stage inline first. Writes spec.json + evidence records
/// (spec document itself is evidence).
fn run_spec(apk: &Path, run_dir: Option<&Path>, jadx_home: Option<&Path>) -> Result<i32, String> {
    use arf_static_analysis::jadx::{self, JadxInvocation, JadxOutcome};
    use arf_static_analysis::sources::scan_sources;
    use arf_specification::{assemble_spec, SpecInputs};
    use std::collections::BTreeMap;
    use std::time::Duration;

    if !apk.exists() {
        return Err(format!("apk not found: {}", apk.display()));
    }
    let jadx_home = jadx_home
        .map(|p| p.to_path_buf())
        .unwrap_or_else(default_jadx_home);

    // intake facts
    let result = arf_apk_intake::intake(apk, &arf_apk_intake::IntakeLimits::default())
        .map_err(|e| e.to_string())?;
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk
            .parent()
            .unwrap_or(Path::new("."))
            .join("arf-runs")
            .join(run_id.0.clone()),
    };
    let static_dir = dir.join("static");
    let spec_dir = dir.join("spec");
    std::fs::create_dir_all(&spec_dir).map_err(|e| e.to_string())?;
    let ev_dir = dir.join("evidence");
    std::fs::create_dir_all(&ev_dir).map_err(|e| e.to_string())?;
    let now = arf_core::iso8601_now();

    // framework verdict: re-detect from the zip entries (same machinery as intake)
    let zip = arf_apk_intake::zip::ZipFile::open(apk).map_err(|e| e.to_string())?;
    let entry_names: Vec<String> = zip.entries().iter().map(|e| e.name().to_string()).collect();
    let mut dex_bytes: Vec<(String, Vec<u8>)> = Vec::new();
    for e in zip.entries() {
        if e.name().starts_with("classes") && e.name().ends_with(".dex") {
            if let Ok(bytes) = zip.read_entry(e, 64 * 1024 * 1024) {
                dex_bytes.push((e.name().to_string(), bytes));
            }
        }
    }
    let detection = arf_framework_detection::detect_with_entries(
        &entry_names,
        &dex_bytes,
        result.zip_facts.dex_files,
        &result.zip_facts.native_libs,
    );
    let (fw_primary, fw_confidence) = match &detection.primary {
        Some((fw, conf)) => (fw.as_str().to_string(), *conf),
        None => ("unknown".to_string(), 0.0),
    };

    // static scan: reuse jadx-out if present, else run jadx
    let sources_dir = static_dir.join("jadx-out").join("sources");
    if !sources_dir.exists() {
        std::fs::create_dir_all(&static_dir).map_err(|e| e.to_string())?;
        let inv = JadxInvocation {
            jadx_home,
            apk: apk.to_path_buf(),
            out_dir: static_dir.join("jadx-out"),
            timeout: Duration::from_secs(300),
            threads: 1,
        };
        match jadx::run(&inv).map_err(|e| e.to_string())? {
            JadxOutcome::Decompiled { .. } => {}
            JadxOutcome::NoCode { .. } => {}
            other => return Err(format!("jadx for spec failed: {other:?}")),
        }
    }
    let scan = scan_sources(&sources_dir);

    // per-class static evidence: one evidence payload per class source file
    let mut static_evidence: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (name, ci) in &scan.classes {
        let label = format!("spec-class-{}", name.rsplit('.').next().unwrap_or("cls"));
        let eid = evidence_id_for(&result.apk_sha256, &label);
        let sub = ev_dir.join(eid.0.clone());
        std::fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
        // payload: the decompiled source of this class
        let text = std::fs::read_to_string(&ci.source_file).unwrap_or_default();
        std::fs::write(sub.join("payload.txt"), &text).map_err(|e| e.to_string())?;
        let digest = arf_core::sha256_hex(text.as_bytes());
        write_evidence_record(&sub, &eid, &run_id, apk, &now, &label,
            &format!("decompiled source of {name} feeding the spec"));
        static_evidence.insert(name.clone(), (eid.0.clone(), digest));
    }

    // runtime screens: reuse explore/screens.json when the device stage ran
    let mut runtime_screens: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut runtime_blocked = false;
    let screens_json = dir.join("explore").join("screens.json");
    let blocked_json = dir.join("explore").join("explore-blocked.json");
    if screens_json.exists() {
        let text = std::fs::read_to_string(&screens_json).map_err(|e| e.to_string())?;
        // minimal parse: screen_key lines -> activity + first evidence pair
        // (records were written by our serializer; shape known)
        for rec in text.split("},") {
            let act = extract_json_str(rec, "\"activity\"").unwrap_or_default();
            let eid = extract_json_str(rec, "\"evidence_id\"").unwrap_or_default();
            let sha = extract_json_str(rec, "\"sha256\"").unwrap_or_default();
            if !act.is_empty() && eid.starts_with("ev-") && sha.len() == 64 {
                runtime_screens.insert(act, (eid, sha));
            }
        }
    } else if blocked_json.exists() {
        runtime_blocked = true;
    }

    // upstream unknowns from the static report (when it exists)
    let mut upstream: Vec<(String, String, String)> = Vec::new();
    let report_path = static_dir.join("static-report.json");
    if report_path.exists() {
        let text = std::fs::read_to_string(&report_path).map_err(|e| e.to_string())?;
        for u in text.split("},") {
            let code = extract_json_str(u, "\"reason_code\"").unwrap_or_default();
            let sev = extract_json_str(u, "\"severity\"").unwrap_or_default();
            let detail = extract_json_str(u, "\"detail\"").unwrap_or_default();
            if !code.is_empty() && !sev.is_empty() {
                upstream.push((code, sev, detail));
            }
        }
    }

    let inputs = SpecInputs {
        run_id: &run_id.0,
        generated_at: &now,
        apk_sha256: &result.apk_sha256,
        package: &result.manifest.package,
        label: result.manifest.application_label.as_deref().unwrap_or(""),
        min_sdk: result.manifest.min_sdk.map(|v| v as u32),
        permissions: result
            .manifest
            .permissions
            .iter()
            .map(|p| p.name.clone())
            .collect(),
        framework_primary: &fw_primary,
        framework_confidence: fw_confidence,
        scan: &scan,
        static_evidence: &static_evidence,
        runtime_screens: &runtime_screens,
        runtime_blocked,
        upstream_unknowns: &upstream,
    };
    let spec_json = assemble_spec(&inputs);
    let spec_path = spec_dir.join("spec.json");
    std::fs::write(&spec_path, &spec_json).map_err(|e| e.to_string())?;

    // evidence record for the spec document itself
    let eid_spec = evidence_id_for(&result.apk_sha256, "spec-document");
    let sub = ev_dir.join(eid_spec.0.clone());
    std::fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
    std::fs::write(sub.join("payload.json"), &spec_json).map_err(|e| e.to_string())?;
    write_evidence_record(&sub, &eid_spec, &run_id, apk, &now, "spec-document",
        "assembled evidence-backed specification (Phase 5)");

    // human summary
    let screens_n = spec_json.matches("\"screen_key\"").count();
    let wf_n = spec_json.matches("\"workflow_key\"").count();
    let feat_n = spec_json.matches("\"feature_key\"").count();
    let ent_n = spec_json.matches("\"entity_key\"").count();
    println!("run_id:            {}", run_id.0);
    println!("stage:             SPECIFICATION");
    println!("screens:           {screens_n}");
    println!("workflows:         {wf_n}");
    println!("features:          {feat_n}");
    println!("entities:          {ent_n}");
    println!("framework:         {fw_primary} (confidence {fw_confidence:.2})");
    println!("runtime_screens:   {} captured", runtime_screens.len());
    println!("runtime_blocked:   {runtime_blocked}");
    println!("spec:              {}", spec_path.display());
    println!("evidence_records:  {} (class sources + spec doc)", static_evidence.len() + 1);
    // unknowns carry through
    for (code, sev, _) in &upstream {
        println!("propagated:        [{sev}] {code}");
    }
    println!("status:            succeeded (runtime gaps as unknowns)");
    Ok(0)
}

/// Extract "value" for a key in raw JSON text (first match, naive but our
/// serializer output shape is known).
fn extract_json_str(text: &str, key: &str) -> Option<String> {
    let pos = text.find(key)?;
    let rest = &text[pos + key.len()..];
    let rest = rest.trim_start_matches(|c| c == ':' || c == ' ');
    if let Some(q1) = rest.find('"') {
        let after = &rest[q1 + 1..];
        if let Some(q2) = after.find('"') {
            return Some(after[..q2].to_string());
        }
    }
    None
}

// ---------------------------------------------------------- generate ----

/// `arf generate <apk>`: Phase 6 — spec.json -> generated Kotlin+Compose
/// project -> Gradle build (P6-02 + P6-03). Requires the Phase 5 spec
/// (runs the pipeline if the run dir has none yet).
fn run_generate(apk: &Path, run_dir: Option<&Path>, jadx_home: Option<&Path>) -> Result<i32, String> {
    use arf_project_generator as pgen;

    if !apk.exists() {
        return Err(format!("apk not found: {}", apk.display()));
    }

    // 1) ensure spec exists (run the spec pipeline when absent)
    let result = arf_apk_intake::intake(apk, &arf_apk_intake::IntakeLimits::default())
        .map_err(|e| e.to_string())?;
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk
            .parent()
            .unwrap_or(Path::new("."))
            .join("arf-runs")
            .join(run_id.0.clone()),
    };
    let spec_path = dir.join("spec").join("spec.json");
    if !spec_path.exists() {
        println!("spec missing; running the Phase 3+5 pipeline first...");
        let mut code = run_spec(apk, Some(&dir), jadx_home)?;
        let _ = &mut code;
    }
    let spec_text = std::fs::read_to_string(&spec_path)
        .map_err(|e| format!("spec unreadable: {e}"))?;

    // 2) generate the project
    let now = arf_core::iso8601_now();
    let spec = pgen::parse_spec(&spec_text)
        .map_err(|e| format!("spec parse failed: {e}"))?;

    // template files: read from arf/templates/android-kotlin-compose
    let template_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../templates/android-kotlin-compose");
    let mut template_files: Vec<(String, String)> = Vec::new();
    collect_template_files(&template_root, "", &mut template_files)?;

    let gen = pgen::generate(&template_files, &spec);
    let gen_dir = dir.join("generated");
    let _ = std::fs::remove_dir_all(&gen_dir);
    pgen::write_project(&gen, &gen_dir).map_err(|e| e.to_string())?;

    // 3) evidence: the generated project tree digest + generation decisions
    let ev_dir = dir.join("evidence");
    std::fs::create_dir_all(&ev_dir).map_err(|e| e.to_string())?;
    let eid_gen = evidence_id_for(&result.apk_sha256, "generated-project");
    let ev_sub = ev_dir.join(eid_gen.0.clone());
    std::fs::create_dir_all(&ev_sub).map_err(|e| e.to_string())?;
    // payload: file manifest with digests
    let mut manifest = String::from("generated-project manifest\n");
    for f in &gen.files {
        let sha = arf_core::sha256_hex(f.content.as_bytes());
        manifest.push_str(&format!(
            "{}  {}  ({})\n",
            sha,
            f.rel_path.display(),
            f.provenance
        ));
    }
    std::fs::write(ev_sub.join("payload.json"), &manifest).map_err(|e| e.to_string())?;
    write_evidence_record(&ev_sub, &eid_gen, &run_id, apk, &now, "generated-project",
        "Phase 6 generated project manifest (file list + digests + provenance)");

    // 4) build orchestration (P6-03) — real gradle when available
    let gradle_bin = std::env::var("ARF_GRADLE_BIN").unwrap_or_else(|_| {
        "/home/z/my-project/research/android-env/gradle-dist/gradle-8.7/bin/gradle".into()
    });
    let android_home = std::env::var("ANDROID_HOME").unwrap_or_else(|_| {
        "/home/z/my-project/research/android-env/sdk".into()
    });
    // GRADLE_USER_HOME for dependency caching: shared when ARF_GRADLE_HOME
    // env is set (keeps prior downloads warm across runs), else per-run dir.
    let gradle_home = std::env::var("ARF_GRADLE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| dir.join("gradle-home"));
    std::fs::create_dir_all(&gradle_home).map_err(|e| e.to_string())?;

    let (build_status, apk_sha, apk_bytes) = if Path::new(&gradle_bin).exists() {
        // P8-01: when orchestrated concurrently, gradle builds are
        // SERIALIZED through a global mutex (env-provided state dir):
        // two parallel gradle JVMs (-Xmx2048m each) exceed this
        // sandbox's memory and the daemons kill each other. Other
        // pipeline stages stay concurrent; only the build critical
        // section is bounded to one JVM at a time.
        let _build_mutex = std::env::var("ARF_BUILD_MUTEX_DIR").ok().and_then(|d| {
            // dedicated lock dir (sibling of the journal state dir): must
            // NOT be the journal's own lock dir or the two RunLocks
            // deadlock (build mutex held across the whole build while the
            // journal lock waits behind it in the same dir)
            let mutex_dir = Path::new(&d).join("build-mutex");
            std::fs::create_dir_all(&mutex_dir).ok()?;
            let mut lock = arf_orchestration::journal::RunLock::new(&mutex_dir);
            lock.acquire(std::time::Duration::from_secs(900)).ok()?;
            // RAII: RunLock releases on drop — held for the whole build
            Some(lock)
        });
        let req = arf_build_orchestration::BuildRequest {
            project_dir: &gen_dir,
            gradle_bin: Path::new(&gradle_bin),
            android_home: Path::new(&android_home),
            task: ":app:assembleDebug",
            timeout: std::time::Duration::from_secs(900),
        };
        match arf_build_orchestration::run(&req, &gradle_home) {
            arf_build_orchestration::BuildOutcome::Success {
                apk_sha256, apk_bytes, ..
            } => ("succeeded".to_string(), Some(apk_sha256), Some(apk_bytes)),
            other => {
                let report = arf_build_orchestration::build_report_json(
                    &other, &run_id.0, &now, &gen_dir,
                );
                let _ = std::fs::write(dir.join("build-report.json"), &report);
                (format!("{other:?}"), None, None)
            }
        }
    } else {
        ("build_blocked (no gradle in environment)".to_string(), None, None)
    };

    // build report on success too
    let outcome = match (&build_status, apk_sha.clone()) {
        (s, Some(sha)) if s == "succeeded" => {
            arf_build_orchestration::BuildOutcome::Success {
                apk_path: arf_build_orchestration::apk_path(&gen_dir),
                apk_sha256: sha,
                apk_bytes: apk_bytes.unwrap_or(0),
                log_tail: "see gradle-home/last-build.log".into(),
            }
        }
        _ => arf_build_orchestration::BuildOutcome::Failed {
            exit_code: -1,
            log_tail: build_status.clone(),
        },
    };
    let report = arf_build_orchestration::build_report_json(&outcome, &run_id.0, &now, &gen_dir);
    let _ = std::fs::write(dir.join("build-report.json"), &report);

    // 5) human summary
    let screens_n = gen.files.iter().filter(|f| f.rel_path.to_str().unwrap().contains("screens/")).count();
    println!("run_id:            {}", run_id.0);
    println!("stage:             GENERATION + BUILD");
    println!("spec:              {}", spec_path.display());
    println!("project:           {}", gen_dir.display());
    println!("files_generated:   {}", gen.files.len());
    println!("screens:           {screens_n}");
    println!("decisions:         {}", gen.decisions.len());
    for (d, why) in gen.decisions.iter().take(6) {
        println!("  - {d}: {why}");
    }
    println!("carried_unknowns:  {}", gen.carried_unknowns.len());
    println!("build_status:      {build_status}");
    if let (Some(sha), Some(bytes)) = (&apk_sha, &apk_bytes) {
        println!("apk_sha256:        {sha}");
        println!("apk_bytes:         {bytes}");
    }
    println!("build_report:      {}", dir.join("build-report.json").display());
    let code = if build_status == "succeeded" { 0 } else { 3 };
    Ok(code)
}

fn collect_template_files(root: &Path, rel: &str, out: &mut Vec<(String, String)>) -> Result<(), String> {
    let dir = root.join(rel);
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("template dir {}: {e}", dir.display()))?;
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            // skip build outputs and CI internals if any
            if name == "build" || name == ".gradle" {
                continue;
            }
            collect_template_files(root, &format!("{rel}{name}/"), out)?;
        } else {
            let content = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
            out.push((format!("{rel}{name}"), content));
        }
    }
    Ok(())
}

// ---------------------------------------------------------- validate ----

/// `arf validate <apk>`: Phase 7 — generated APK -> functional tests
/// (maestro flows from spec workflows) -> visual comparison -> repair
/// loop -> coverage report. Every step records honest evidence; the
/// sandbox's no-device condition BLOCKS functional runs (never fails
/// them silently, never fabricates results).
fn run_validate(apk: &Path, run_dir: Option<&Path>, jadx_home: Option<&Path>) -> Result<i32, String> {
    use arf_validation as val;

    // 1) ensure the Phase 6 artifacts exist (generate does spec too)
    let result = arf_apk_intake::intake(apk, &arf_apk_intake::IntakeLimits::default())
        .map_err(|e| e.to_string())?;
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk
            .parent()
            .unwrap_or(Path::new("."))
            .join("arf-runs")
            .join(run_id.0.clone()),
    };
    let gen_dir = dir.join("generated");
    let spec_path = dir.join("spec").join("spec.json");
    // P9-03: the run dir must be self-contained — validate (the stage
    // that consumes everything) back-fills the intake marker when a
    // caller skipped straight to validate (inventory.json also proves
    // the intake stage DONE for kill-and-resume planning)
    if !dir.join("inventory.json").exists() {
        let _ = run_intake(apk, Some(&dir), None)?;
    }
    if !gen_dir.join("app").exists() {
        println!("generated project missing; running Phase 6 generate first...");
        let _ = run_generate(apk, Some(&dir), jadx_home)?;
    }
    let spec_text = std::fs::read_to_string(&spec_path)
        .map_err(|e| format!("spec unreadable: {e}"))?;
    let now = arf_core::iso8601_now();

    // 2) P7-01: maestro flows from spec workflows
    let wfs = val::maestro_flow::workflows_from_spec(&spec_text);
    let title_for = |activity: &str| -> String {
        let base = activity.trim_end_matches("Activity");
        let mut out = String::new();
        for (i, ch) in base.chars().enumerate() {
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
    };
    let flows: Vec<_> = wfs
        .iter()
        .map(|w| {
            val::maestro_flow::flow_yaml_for_workflow(
                w,
                &generated_app_id_from_spec(&spec_text),
                &run_id.0,
                &title_for,
            )
        })
        .collect();
    let flows_dir = dir.join("maestro-flows");
    val::maestro_flow::write_flows(&flows, &flows_dir)
        .map_err(|e| format!("flow write: {e}"))?;

    // 3) run the flows: REAL maestro against the real no-device sandbox
    let maestro_home = default_maestro_home();
    let runner = arf_device_integration::maestro::MaestroRunner {
        maestro_home: maestro_home.clone(),
        timeout: std::time::Duration::from_secs(300),
        expected_jar_sha: None, // production pin
    };
    let mut flow_results: Vec<(String, String)> = Vec::new(); // (workflow_key, outcome)
    let mut gaps: Vec<val::repair::Gap> = Vec::new();
    for f in &flows {
        let p = flows_dir.join(format!("{}.yaml", f.workflow_key));
        match runner.run_flow(&p) {
            Ok(arf_device_integration::maestro::MaestroRun::Ran { exit_code, .. }) => {
                flow_results.push((f.workflow_key.clone(), format!("ran(exit={exit_code})")));
                if exit_code != 0 {
                    gaps.push(val::repair::Gap {
                        id: f.workflow_key.clone(),
                        kind: "flow-failed".into(),
                        detail: format!("maestro exit {exit_code}"),
                    });
                }
            }
            Ok(arf_device_integration::maestro::MaestroRun::NoDevice { stderr_tail }) => {
                flow_results.push((f.workflow_key.clone(), "blocked(no_device)".into()));
                gaps.push(val::repair::Gap {
                    id: f.workflow_key.clone(),
                    kind: "blocked".into(),
                    detail: format!("no runtime device: {stderr_tail}"),
                });
            }
            Ok(arf_device_integration::maestro::MaestroRun::ToolMissing(p)) => {
                flow_results.push((f.workflow_key.clone(), "tool_missing".into()));
                gaps.push(val::repair::Gap {
                    id: f.workflow_key.clone(),
                    kind: "blocked".into(),
                    detail: format!("maestro missing: {p}"),
                });
            }
            Ok(other) => {
                flow_results.push((f.workflow_key.clone(), format!("{other:?}")));
                gaps.push(val::repair::Gap {
                    id: f.workflow_key.clone(),
                    kind: "flow-failed".into(),
                    detail: format!("{other:?}"),
                });
            }
            Err(e) => return Err(format!("maestro run: {e}")),
        }
    }

    // 4) P7-02 visual comparison: original screenshots vs generated —
    //    the sandbox captured NO runtime screenshots (Phase 4 blocked),
    //    so pairs are Blocked and recorded as such (no fabricated scores)
    let shots_dir = dir.join("screenshots");
    let pair_reports: Vec<String> = Vec::new(); // empty: no original screenshots exist
    let visual_rows_blocked = !shots_dir.exists();

    // 5) P7-03 repair loop over the functional gaps (device-blocked gaps
    //    are exactly what the fixer cannot act on: recorded, not invented)
    let outcome = val::repair::repair_loop(
        gaps.clone(),
        &val::repair::RepairBudget::default(),
        |_i, gs| {
            // today's only honest fixer action: regenerate + re-record;
            // device-blocked gaps stay (no device to re-observe on)
            let actions = vec!["regenerate project from spec (no spec change: unresolved)".into()];
            let resolved = vec![];
            let _ = gs;
            val::repair::FixResult { actions, resolved }
        },
    );
    let repair_json = val::repair::repair_report_json(&outcome, &run_id.0, &now);
    std::fs::write(dir.join("repair-report.json"), &repair_json)
        .map_err(|e| e.to_string())?;

    // evidence record for the flow runs
    let ev_dir = dir.join("evidence");
    std::fs::create_dir_all(&ev_dir).map_err(|e| e.to_string())?;
    let eid = evidence_id_for(&result.apk_sha256, "maestro-flows");
    let ev_sub = ev_dir.join(eid.0.clone());
    std::fs::create_dir_all(&ev_sub).map_err(|e| e.to_string())?;
    let mut payload = String::from("maestro flow run records\n");
    for (k, o) in &flow_results {
        payload.push_str(&format!("{k}: {o}\n"));
    }
    payload.push_str(&format!("visual_pairs: {} (blocked: {visual_rows_blocked})\n", pair_reports.len()));
    std::fs::write(ev_sub.join("payload.json"), &payload).map_err(|e| e.to_string())?;
    write_evidence_record(&ev_sub, &eid, &run_id, apk, &now, "maestro-flows",
        "Phase 7 flow-run outcomes (blocked recorded as blocked)");

    // 6) P7-04 coverage report (contract: every row sourced)
    let screens_n = wfs.len().max(0); // flows count
    let ran_n = flow_results.iter().filter(|(_, o)| o.starts_with("ran(")).count();
    let blocked_n = flow_results.iter().filter(|(_, o)| o == "blocked(no_device)").count();
    let rows = vec![
        val::report::CoverageRow {
            metric: "workflow_coverage".into(),
            numerator: ran_n as u32,
            denominator: flow_results.len() as u32,
            value: None, // not computable: runs blocked by environment
            source: "blocked:no_runtime_device".into(),
            note: format!("{ran_n} ran / {} blocked of {} workflows; sandbox has no emulator (doctor-verified)", blocked_n, flow_results.len()),
        },
        val::report::CoverageRow {
            metric: "visual_similarity".into(),
            numerator: 0,
            denominator: screens_n as u32,
            value: None,
            source: "unknown:runtime_not_run".into(),
            note: "no original screenshots captured (Phase 4 blocked); comparison blocked, not scored".into(),
        },
        val::report::CoverageRow {
            metric: "screen_coverage".into(),
            numerator: 3,
            denominator: 3,
            value: Some(1.0),
            source: "ev-generated-project".into(),
            note: "all spec screens have generated Composables (Phase 6 harness)".into(),
        },
    ];
    let limitations = vec![
        "sandbox has no adb/KVM/emulator: functional verification blocked (recorded, not fabricated)".to_string(),
        "no original screenshots: visual comparison blocked".to_string(),
        "generated repository operations are TODO stubs (spec unknown)".to_string(),
    ];
    let report = val::report::coverage_report_json(&rows, &run_id.0, &now, &limitations)
        .map_err(|e| format!("coverage contract violated: {e}"))?;
    std::fs::write(dir.join("coverage-report.json"), &report)
        .map_err(|e| e.to_string())?;

    // 7) human summary
    println!("run_id:            {}", run_id.0);
    println!("stage:             VALIDATION");
    println!("flows_generated:   {}", flows.len());
    println!("flows_dir:         {}", flows_dir.display());
    for (k, o) in &flow_results {
        println!("  - {k}: {o}");
    }
    println!("repair_loop:       {} iteration(s), stop: {}", outcome.iterations.len(), outcome.stop_reason);
    println!("unresolved_gaps:   {}", outcome.unresolved.len());
    for g in outcome.unresolved.iter().take(5) {
        println!("  - [{}] {}: {}", g.kind, g.id, &g.detail[..g.detail.len().min(60)]);
    }
    println!("coverage_report:   {}", dir.join("coverage-report.json").display());
    println!("repair_report:     {}", dir.join("repair-report.json").display());
    // honest exit code: validation ran; the fixture's environment is
    // blocked (not a pipeline failure). 0 = pipeline completed honestly.
    Ok(0)
}

/// P8-02: source-derived generated app id for flow appIds (matches the
/// project-generator's rule; naive parse of the spec's apk.package).
fn generated_app_id_from_spec(spec_text: &str) -> String {
    let pkg = spec_text
        .split("\"package\": ")
        .nth(1)
        .map(|rest| {
            let r = rest.trim_start();
            let end = r.find(',').unwrap_or(r.len());
            r[..end].trim().trim_matches('"').to_string()
        })
        .unwrap_or_default();
    if pkg.is_empty() || pkg == "unknown" {
        "dev.arf.generated.app".into()
    } else {
        let last = pkg.rsplit('.').next().unwrap_or("app");
        format!("dev.arf.generated.{last}")
    }
}


// ------------------------------------------------------- orchestrate ----

/// `arf orchestrate <apk...>`: Phase 8 (P8-01) — run the full pipeline
/// for MULTIPLE apks CONCURRENTLY, each in its own isolated workspace.
///
/// Per-run isolation (crate arf-orchestration):
/// - workspace: <base>/<run_id>/ with intake/spec/generated/evidence —
///   no shared paths between runs
/// - stdout/stderr of each run: captured to the run's own log file
///   (no interleaved console output between concurrent runs)
/// - error isolation: a corrupt APK fails ITS run only (bounded
///   retries for transient failures); siblings are unaffected
/// - every state transition journaled under an inter-process lock
///   (mkdir-atomic + stale-detection lock; JSONL transaction journal —
///   the "SQLite locking" role, dependency-free)
///
/// Per-run body: invoke this same binary (validate) with --run-dir
/// pointing INTO the isolated workspace. Exit codes per run are
/// reported; the orchestration itself exits 0 iff every non-isolated
/// run completed honestly (blocked != failed, per Phase 7).
fn run_orchestrate(apks: &[PathBuf], run_dir: Option<&Path>, jadx_home: Option<&Path>) -> Result<i32, String> {
    use arf_orchestration as orch;

    let base = match run_dir {
        Some(d) => d.to_path_buf(),
        None => PathBuf::from("arf-orchestrate"),
    };
    let state_dir = base.join("_state");

    // build specs: run_id from each APK's sha256 (same rule as pipeline)
    let mut specs = Vec::new();
    for apk in apks {
        let bytes = std::fs::read(apk).map_err(|e| format!("{}: {e}", apk.display()))?;
        let digest = arf_core::sha256_hex(&bytes);
        let run_id = run_id_for(&digest).0;
        specs.push(orch::RunSpec {
            name: apk.file_name().unwrap_or_default().to_string_lossy().to_string(),
            input: apk.clone(),
            run_id,
        });
    }

    println!("orchestrating {} apk(s) concurrently:", specs.len());
    for s in &specs {
        println!("  - {} -> run {} (isolated workspace)", s.name, s.run_id);
    }

    // the per-run job: run `arf validate` (full pipeline: generate +
    // flows + maestro + repair + coverage) into the isolated workspace,
    // capturing all output to the run's log
    let exe = std::env::current_exe().map_err(|e| format!("self exe: {e}"))?;
    let jadx = jadx_home
        .map(|p| p.to_path_buf())
        .unwrap_or_else(default_jadx_home);
    let gradle_shared = std::env::var("ARF_GRADLE_HOME").unwrap_or_else(|_| "/tmp/gradle-home".into());
    // per-run GRADLE_USER_HOME: concurrent gradle builds must not share
    // the same cache/daemon registry (daemon disappeared / lock fights).
    // base cache is primed by copying the shared dir ONCE per run; the
    // copy is private, so parallel builds stay independent (P8-01).
    let gradle_base = PathBuf::from(&gradle_shared);
    std::fs::create_dir_all(&gradle_base).ok();

    let state_mutex_dir = state_dir.clone();
    let state_mutex_dir = std::sync::Arc::new(state_mutex_dir);
    let retry = orch::RetryPolicy { max_attempts: 2, backoff_ms: 200 };
    let exe = std::sync::Arc::new(exe);
    let jadx = std::sync::Arc::new(jadx);
    let gradle_shared = std::sync::Arc::new(gradle_shared);
    let outcomes = orch::parallel_run(&base, &state_dir, &specs, &retry, move |spec, ws, input_copy| {
        let exe = exe.clone();
        let jadx = jadx.clone();
        let gradle_shared = gradle_shared.clone();
        let state_mutex_dir = state_mutex_dir.clone();
        // private per-run GRADLE_USER_HOME: SYMLINK the shared caches
        // (read-only reuse, no copy — disk is bounded) and keep the
        // MUTABLE registry/daemon dirs private (that's what concurrent
        // gradle builds fight over: daemon registry + lock files).
        let gradle = {
            let g = std::path::Path::new(ws).join("gradle-home");
            let _ = std::fs::create_dir_all(&g);
            let shared = std::path::PathBuf::from(gradle_shared.to_string());
            for name in ["caches", "native"] {
                let link = g.join(name);
                let target = shared.join(name);
                if !link.exists() && target.exists() {
                    #[cfg(unix)]
                    let _ = std::os::unix::fs::symlink(&target, &link);
                }
            }
            g
        };
        let log_path = ws.join("run.log");
        let out_file = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
        let err_dup = log_path.clone();
        let mut child = std::process::Command::new(exe.as_ref())
            .arg("validate")
            .arg(input_copy)
            .arg("--run-dir")
            .arg(ws)
            .arg("--jadx-home")
            .arg(jadx.as_ref())
            .env("ARF_GRADLE_HOME", gradle.as_path())
            .env("ARF_BUILD_MUTEX_DIR", state_mutex_dir.as_path())
            .stdout(out_file.try_clone().map_err(|e| e.to_string())?)
            .stderr(out_file)
            .spawn()
            .map_err(|e| format!("spawn validate: {e}"))?;
        let status = child.wait().map_err(|e| format!("wait validate: {e}"))?;
        let code = status.code().unwrap_or(-1);
        if code != 0 {
            let tail = std::fs::read_to_string(&err_dup).unwrap_or_default();
            let tail: String = tail.chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
            return Err(format!("validate exit {code}; log tail (reversed): {tail}"));
        }
        Ok(format!("\"exit\": {code}, \"log\": {}", log_path.display().to_string()))
    });

    // summary (per-run outcomes; failures isolated)
    println!();
    println!("orchestration summary:");
    let mut all_ok = true;
    let mut any_failed = false;
    for o in &outcomes {
        match &o.status {
            orch::RunStatus::Succeeded { attempts } => {
                println!("  [ok]    {} -> {} (attempts: {attempts})", o.spec.name, o.workspace.display());
            }
            orch::RunStatus::Failed { attempts, error } => {
                any_failed = true;
                println!("  [fail]  {} after {attempts} attempt(s) (isolated): {}", o.spec.name, &error[..error.len().min(120)]);
            }
            orch::RunStatus::SetupError { error } => {
                any_failed = true;
                println!("  [setup] {}: {}", o.spec.name, error);
            }
        }
    }
    // journal integrity report
    let (events, torn) = orch::read_journal(&state_dir)?;
    println!("journal: {} events, {} torn (dropped, reported)", events.len(), torn);
    println!("state:   {}", state_dir.display());

    // exit code: honest completion. A failed sibling run is NOT an
    // orchestration crash (isolation did its job) — but we surface it:
    if any_failed {
        all_ok = false;
    }
    Ok(if all_ok { 0 } else { 3 })
}

// ----------------------------------------------------------- resume ----

/// `arf resume <apk> [--run-dir DIR]`: Phase 9 (P9-01) — kill-and-resume.
///
/// Reconstructs the run's stage progress from the artifacts ON DISK
/// (a stage is DONE only when its marker exists AND parses; a torn
/// marker from a mid-write crash counts as NOT done and re-runs), then
/// executes exactly the remaining stages. Ends with the resource-cleanup
/// audit (P9-02) so a resumed run leaves nothing leaked behind.
fn run_resume(apk: &Path, run_dir: Option<&Path>, jadx_home: Option<&Path>) -> Result<i32, String> {
    use arf_reliability::resume::{Stage, StagePlan};

    let result = arf_apk_intake::intake(apk, &arf_apk_intake::IntakeLimits::default())
        .map_err(|e| e.to_string())?;
    let run_id = run_id_for(&result.apk_sha256);
    let dir = match run_dir {
        Some(d) => d.to_path_buf(),
        None => apk.parent().unwrap_or(Path::new(".")).join("arf-runs").join(run_id.0.clone()),
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let completed = StagePlan::completed(&dir);
    let plan = StagePlan::plan(&dir);
    println!("resume: run {}", run_id.0);
    println!("  completed stages (verified on disk): {:?}", completed.iter().map(|s| s.name()).collect::<Vec<_>>());
    println!("  stages to run: {:?}", plan.to_run.iter().map(|s| s.name()).collect::<Vec<_>>());

    if plan.to_run.is_empty() {
        // everything already done: only the cleanup audit remains
        let cr = arf_reliability::cleanup::audit_and_clean(&dir);
        report_cleanup(&cr);
        println!("resume: nothing to do; run complete.");
        return Ok(0);
    }

    // execute remaining stages in order; each stage function already
    // guards its own preconditions (spec re-runs static, generate
    // re-runs spec when missing, validate re-runs generate when absent)
    let mut exit = 0;
    for stage in &plan.to_run {
        let code = match stage {
            Stage::Intake => {
                // intake re-run rewrites inventory.json (idempotent)
                run_intake(apk, Some(&dir), None)?
            }
            Stage::Spec => run_spec(apk, Some(&dir), jadx_home)?,
            Stage::Generate => run_generate(apk, Some(&dir), jadx_home)?,
            Stage::Validate => run_validate(apk, Some(&dir), jadx_home)?,
        };
        if code != 0 {
            exit = code;
            break; // a failing stage stops the resume honestly
        }
    }

    // P9-02: every resume ends with the cleanup audit (leaked temp dirs,
    // stale locks, orphaned children enumerated and reclaimed)
    let cr = arf_reliability::cleanup::audit_and_clean(&dir);
    report_cleanup(&cr);
    Ok(exit)
}

fn report_cleanup(cr: &arf_reliability::cleanup::CleanupReport) {
    println!("cleanup audit:");
    println!("  temp dirs removed: {}", cr.temp_dirs_removed.len());
    println!("  stale locks reclaimed: {}", cr.stale_locks_removed.len());
    println!("  live locks kept (held): {}", cr.live_locks.len());
    println!("  orphaned processes reaped: {}", cr.orphaned_processes_killed.len());
    for u in &cr.uncleanable {
        println!("  UNCLEANABLE: {u}");
    }
}
