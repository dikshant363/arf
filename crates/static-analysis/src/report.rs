//! P3-03: static report with severity-graded unknowns.
//!
//! Every static gap lands in `unknowns` with a severity — never silent
//! success. Severities:
//! - blocking: the fact is required for recreation and could not be
//!   established (e.g. no dex at all).
//! - degraded: partial evidence; the fact is probably right but coverage
//!   is incomplete (e.g. jadx per-method errors).
//! - info: known limitation, does not change the verdict (e.g. resource
//!   references not resolved).

use arf_core::jsonw::s;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Degraded,
    Blocking,
}

impl Severity {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Degraded => "degraded",
            Severity::Blocking => "blocking",
        }
    }
}

/// One unknown with severity and a machine-checkable reason code.
#[derive(Debug, Clone)]
pub struct Unknown {
    pub reason_code: String,
    pub severity: Severity,
    pub detail: String,
}

/// The STATIC_ANALYSIS report (assembled by the CLI into
/// static-report.json; schema: schemas/static-report.schema.json).
#[derive(Debug, Default)]
pub struct StaticReport {
    pub classes: BTreeMap<String, ClassFacts>,
    pub unknowns: Vec<Unknown>,
    pub coverage: Coverage,
}

#[derive(Debug, Default, Clone)]
pub struct ClassFacts {
    pub superclass: String,
    pub kind: String, // "activity" | "data_model" | "data_repository" | "plain"
    pub methods: Vec<String>,
    pub fields: Vec<(String, String)>,
    pub route_constants: Vec<(String, String)>,
    pub starts_activities: Vec<String>,
    pub intent_extras_read: Vec<String>,
    pub intent_extras_written: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Coverage {
    pub dex_classes: usize,
    pub decompiled_classes: usize,
    pub jadx_errors: usize,
    pub jadx_warns: usize,
    pub decompile_ratio: f64,
}

impl StaticReport {
    /// Highest severity present (exit-status policy).
    pub fn worst_severity(&self) -> Severity {
        self.unknowns
            .iter()
            .map(|u| u.severity)
            .max()
            .unwrap_or(Severity::Info)
    }

    pub fn to_json(&self, run_id: &str, generated_at: &str, evidence_ids: &[String]) -> String {
        let refs: Vec<(String, String)> = evidence_ids
            .iter()
            .map(|e| (e.clone(), "0".repeat(64)))
            .collect();
        self.to_json_with_refs(run_id, generated_at, &refs)
    }

    /// Serialize with full evidence refs (id + payload sha256).
    pub fn to_json_with_refs(&self, run_id: &str, generated_at: &str, refs: &[(String, String)]) -> String {
        let mut o = String::new();
        o.push_str("{\n");
        o.push_str(&format!("  \"schema_version\": {},\n", s("0.1.0")));
        o.push_str(&format!("  \"run_id\": {},\n", s(run_id)));
        o.push_str(&format!("  \"generated_at\": {},\n", s(generated_at)));
        o.push_str(&format!(
            "  \"generated_by\": {{\"name\": {}, \"version\": {}}},\n",
            s("arf-static-analysis"),
            s("0.1.0")
        ));
        o.push_str(&format!(
            "  \"stage\": {},\n",
            s("STATIC_ANALYSIS")
        ));

        // coverage
        o.push_str(&format!(
            "  \"coverage\": {{\"dex_classes\": {}, \"decompiled_classes\": {}, \"jadx_errors\": {}, \"jadx_warns\": {}, \"decompile_ratio\": {:.3}}},\n",
            self.coverage.dex_classes,
            self.coverage.decompiled_classes,
            self.coverage.jadx_errors,
            self.coverage.jadx_warns,
            self.coverage.decompile_ratio
        ));

        // classes
        o.push_str("  \"classes\": {");
        let n = self.classes.len();
        for (i, (name, cf)) in self.classes.iter().enumerate() {
            o.push_str(&format!("\n    {}: {{", s(name)));
            o.push_str(&format!("\n      \"superclass\": {},", s(&cf.superclass)));
            o.push_str(&format!("\n      \"kind\": {},", s(&cf.kind)));
            let methods = cf
                .methods
                .iter()
                .map(|m| s(m))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!("\n      \"methods\": [{methods}],"));
            let fields = cf
                .fields
                .iter()
                .map(|(n, t)| format!("{{\"name\": {}, \"type\": {}}}", s(n), s(t)))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!("\n      \"fields\": [{fields}],"));
            let routes = cf
                .route_constants
                .iter()
                .map(|(f, v)| format!("{{\"field\": {}, \"value\": {}}}", s(f), s(v)))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!("\n      \"route_constants\": [{routes}],"));
            let starts = cf
                .starts_activities
                .iter()
                .map(|t| s(t))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!("\n      \"starts_activities\": [{starts}],"));
            let read = cf
                .intent_extras_read
                .iter()
                .map(|t| s(t))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!("\n      \"intent_extras_read\": [{read}],"));
            let written = cf
                .intent_extras_written
                .iter()
                .map(|t| s(t))
                .collect::<Vec<_>>()
                .join(", ");
            o.push_str(&format!("\n      \"intent_extras_written\": [{written}]"));
            o.push_str(if i + 1 < n { "},\n" } else { "}\n" });
        }
        o.push_str("  },\n");

        // unknowns with severity
        if self.unknowns.is_empty() {
            o.push_str("  \"unknowns\": [],\n");
        } else {
            o.push_str("  \"unknowns\": [");
            for (i, u) in self.unknowns.iter().enumerate() {
                o.push_str(&format!(
                    "\n    {{\"reason_code\": {}, \"severity\": {}, \"detail\": {}}}",
                    s(&u.reason_code),
                    s(u.severity.as_str()),
                    s(&u.detail)
                ));
                o.push_str(if i + 1 < self.unknowns.len() { "," } else { "\n  ],\n" });
            }
        }

        // evidence refs with payload digests (common.json#/$defs/evidenceRef)
        let evs = refs
            .iter()
            .map(|(id, sha)| format!("{{\"evidence_id\": {}, \"sha256\": {}}}", s(id), s(sha)))
            .collect::<Vec<_>>()
            .join(", ");
        o.push_str(&format!("  \"evidence_refs\": [{evs}]\n"));
        o.push_str("}\n");
        o
    }
}

/// Assemble a StaticReport from a sources scan + jadx outcome + dex class
/// count. This is where the unknowns ledger is populated (P3-03).
pub fn assemble(
    scan: &crate::sources::SourcesScan,
    jadx_errors: usize,
    jadx_warns: usize,
    dex_class_count: Option<usize>,
    dex_present: bool,
) -> StaticReport {
    let mut unknowns: Vec<Unknown> = Vec::new();
    let mut classes = BTreeMap::new();

    if !dex_present {
        unknowns.push(Unknown {
            reason_code: "no_dex".into(),
            severity: Severity::Blocking,
            detail: "APK contains no dex code; classes/screens cannot be extracted \
                     statically; app logic location unknown"
                .into(),
        });
    }

    for (name, ci) in &scan.classes {
        let kind = if ci.superclass.ends_with("Activity") {
            "activity"
        } else if ci.name.ends_with("Repository") || ci.package.ends_with(".data") && !ci.name.contains("Note ") {
            if ci.methods.iter().any(|m| m.starts_with("load") || m.starts_with("save") || m.starts_with("delete")) {
                "data_repository"
            } else {
                "data_model"
            }
        } else {
            "plain"
        };
        classes.insert(
            name.clone(),
            ClassFacts {
                superclass: ci.superclass.clone(),
                kind: kind.to_string(),
                methods: ci.methods.clone(),
                fields: ci.fields.clone(),
                route_constants: ci.string_constants.clone(),
                starts_activities: ci.starts_activities.clone(),
                intent_extras_read: ci.intent_extras_read.clone(),
                intent_extras_written: ci.intent_extras_written.clone(),
            },
        );
    }

    // decompile gaps: jadx per-method errors
    if jadx_errors > 0 {
        unknowns.push(Unknown {
            reason_code: "jadx_method_errors".into(),
            severity: Severity::Degraded,
            detail: format!(
                "jadx reported {jadx_errors} method-level decompile errors; affected \
                 methods carry raw smali comments instead of Java; class-level facts \
                 (names, supers, signatures) remain valid"
            ),
        });
    }

    // coverage vs dex class count
    let decompiled = scan.classes.len();
    let dex_classes = dex_class_count.unwrap_or(decompiled);
    if dex_present && dex_classes > decompiled {
        unknowns.push(Unknown {
            reason_code: "classes_missing_from_scan".into(),
            severity: Severity::Degraded,
            detail: format!(
                "dex declares {dex_classes} classes but only {decompiled} decompiled \
                 sources were parsed"
            ),
        });
    }

    // resource references unresolved (labels etc.) — info grade
    unknowns.push(Unknown {
        reason_code: "resource_refs_unresolved".into(),
        severity: Severity::Info,
        detail: "resource references (@string/...) in code are not resolved to \
                 values; runtime capture (Phase 4+) or resources.arsc parsing will \
                 supply them"
            .into(),
    });

    // runtime behavior unknown — always honest
    unknowns.push(Unknown {
        reason_code: "runtime_behavior_not_observed".into(),
        severity: Severity::Info,
        detail: "static analysis cannot observe runtime behavior, network calls, or \
                 dynamic code loading"
            .into(),
    });

    let ratio = if dex_classes == 0 {
        0.0
    } else {
        decompiled as f64 / dex_classes as f64
    };

    StaticReport {
        classes,
        unknowns,
        coverage: Coverage {
            dex_classes,
            decompiled_classes: decompiled,
            jadx_errors,
            jadx_warns,
            decompile_ratio: ratio,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_ordering() {
        assert!(Severity::Blocking > Severity::Degraded);
        assert!(Severity::Degraded > Severity::Info);
        assert_eq!(Severity::Info.as_str(), "info");
    }

    #[test]
    fn no_dex_is_blocking_unknown() {
        let scan = crate::sources::SourcesScan::default();
        let r = assemble(&scan, 0, 0, None, false);
        assert_eq!(r.worst_severity(), Severity::Blocking);
        assert!(r
            .unknowns
            .iter()
            .any(|u| u.reason_code == "no_dex" && u.severity == Severity::Blocking));
    }

    #[test]
    fn jadx_errors_are_degraded() {
        let scan = crate::sources::SourcesScan::default();
        let r = assemble(&scan, 3, 1, Some(4), true);
        assert!(r
            .unknowns
            .iter()
            .any(|u| u.reason_code == "jadx_method_errors" && u.severity == Severity::Degraded));
    }

    #[test]
    fn json_has_unknowns_with_severity() {
        let scan = crate::sources::SourcesScan::default();
        let r = assemble(&scan, 0, 0, None, false);
        let j = r.to_json("run-x", "2026-12-10T00:00:00Z", &["ev-abc".into()]);
        assert!(j.contains("\"reason_code\""));
        assert!(j.contains("\"severity\": \"blocking\""));
        assert!(j.contains("\"unknowns\""));
    }
}
