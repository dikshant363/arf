//! arf-framework-detection: FRAMEWORK_DETECTION stage implementation.
//!
//! Scans zip entries for framework markers (file names, dex string hints,
//! native libs) and scores each candidate framework with confidence.
//! Every signal is a concrete, checkable observation.

use arf_apk_intake::IntakeResult;

/// The frameworks ARF knows about (mirrors common.json#/$defs/framework).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Framework {
    KotlinCompose,
    KotlinXmlViews,
    JavaXmlViews,
    Flutter,
    ReactNative,
    Xamarin,
    CordovaIonicWebview,
    Unity,
    Godot,
    NativeNdkOnly,
    HybridWebview,
}

impl Framework {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Framework::KotlinCompose => "kotlin_jetpack_compose",
            Framework::KotlinXmlViews => "kotlin_xml_views",
            Framework::JavaXmlViews => "java_xml_views",
            Framework::Flutter => "flutter",
            Framework::ReactNative => "react_native",
            Framework::Xamarin => "xamarin",
            Framework::CordovaIonicWebview => "cordova_ionic_webview",
            Framework::Unity => "unity",
            Framework::Godot => "godot",
            Framework::NativeNdkOnly => "native_ndk_only",
            Framework::HybridWebview => "hybrid_webview",
        }
    }
}

/// One concrete observation backing a score.
#[derive(Debug, Clone)]
pub struct Signal {
    pub description: String,
    pub weight: f64,
}

/// Scored verdict for one framework.
#[derive(Debug, Clone)]
pub struct FrameworkResult {
    pub framework: Framework,
    pub confidence: f64,
    pub signals: Vec<String>,
    pub method: &'static str,
}

/// Full detection output.
#[derive(Debug)]
pub struct DetectionOutput {
    pub results: Vec<FrameworkResult>,
    pub primary: Option<(Framework, f64)>,
    pub unknowns: Vec<String>,
    pub signals_evaluated: usize,
}

/// Marker rule kinds (documentation only; tables below are the data).
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    EntryName,
    DexString,
}

/// Entry-name markers: files/dirs that betray the framework.
const ENTRY_MARKERS: &[(&str, Framework)] = &[
    // Flutter
    ("libflutter.so", Framework::Flutter),
    ("libapp.so", Framework::Flutter),
    ("flutter_assets", Framework::Flutter),
    ("isolate_snapshot_data", Framework::Flutter),
    // React Native
    ("index.android.bundle", Framework::ReactNative),
    ("libhermes.so", Framework::ReactNative),
    ("libjsc.so", Framework::ReactNative),
    // Cordova / Ionic
    ("www/index.html", Framework::CordovaIonicWebview),
    ("cordova.js", Framework::CordovaIonicWebview),
    // Unity
    ("libunity.so", Framework::Unity),
    ("libil2cpp.so", Framework::Unity),
    ("unity-classes.jar", Framework::Unity),
    ("bin/Data/Resources/unity default resources", Framework::Unity),
    ("assets/bin/Data", Framework::Unity),
    // Godot
    ("libgodot_android.so", Framework::Godot),
    ("assets/godot_project.json", Framework::Godot),
    // Xamarin
    ("libmonodroid.so", Framework::Xamarin),
    ("assemblies/", Framework::Xamarin),
    // Kotlin/Compose vs XML views is decided via dex strings + resources
];

/// DEX string markers: substring hits inside classes*.dex.
const DEX_MARKERS: &[(&str, Framework, f64)] = &[
    ("Landroidx/compose/runtime/", Framework::KotlinCompose, 0.45),
    ("Landroidx/compose/ui/", Framework::KotlinCompose, 0.4),
    ("Landroidx/compose/material/", Framework::KotlinCompose, 0.4),
    ("Lkotlin/", Framework::KotlinCompose, 0.2),
    ("Lkotlinx/", Framework::KotlinCompose, 0.25),
    ("Landroid/support/v7/", Framework::JavaXmlViews, 0.15),
    ("Landroidx/appcompat/", Framework::KotlinCompose, 0.3),
    ("Lkotlinx/serialization", Framework::KotlinCompose, 0.15),
    ("Lcom/facebook/react/", Framework::ReactNative, 0.9),
    ("Lio/flutter/", Framework::Flutter, 0.9),
    ("Lmono/android/", Framework::Xamarin, 0.9),
    ("Lorg/apache/cordova/", Framework::CordovaIonicWebview, 0.9),
    ("Lcom/unity3d/player/", Framework::Unity, 0.9),
    ("Lorg/godotengine/godot/", Framework::Godot, 0.9),
    ("Landroidx/webkit/", Framework::HybridWebview, 0.2),
];

/// Detection with explicit entry-name access (the real entry point used
/// by the CLI, which has the ZipFile handle open).
pub fn detect_with_entries(
    entry_names: &[String],
    dex_bytes: &[(String, Vec<u8>)],
    dex_file_count: usize,
    native_libs: &[(String, String)],
) -> DetectionOutput {
    let mut scores: std::collections::BTreeMap<Framework, (f64, Vec<String>)> =
        std::collections::BTreeMap::new();
    let mut signals_evaluated = 0usize;
    let mut unknowns = Vec::new();

    for e in entry_names {
        for (literal, fw) in ENTRY_MARKERS {
            if e.contains(literal) {
                let entry = scores.entry(*fw).or_insert((0.0, Vec::new()));
                entry.0 += 0.9;
                entry.1.push(format!("entry '{}' present", literal));
                signals_evaluated += 1;
            }
        }
    }

    for (name, bytes) in dex_bytes {
        for (marker, fw, weight) in DEX_MARKERS {
            if contains_substring(bytes, marker.as_bytes()) {
                let entry = scores.entry(*fw).or_insert((0.0, Vec::new()));
                entry.0 += weight;
                entry.1.push(format!("marker '{}' in {}", marker, name));
                signals_evaluated += 1;
            }
        }
    }

    if dex_file_count == 0 {
        let entry = scores.entry(Framework::HybridWebview).or_insert((0.0, Vec::new()));
        entry.0 += 0.3;
        entry.1.push("no classes.dex at all".into());
        unknowns.push("no dex code — app logic location unknown".into());
    }
    if !native_libs.is_empty() {
        let known = native_libs
            .iter()
            .all(|(n, _)| matches!(n.as_str(), "libapp.so" | "libunity.so" | "libil2cpp.so" | "libflutter.so" | "libhermes.so" | "libjsc.so" | "libgodot_android.so" | "libmonodroid.so"));
        if !known {
            unknowns.push(
                "non-framework native libs present; purpose not established by static intake".into(),
            );
        }
    }

    let mut results: Vec<FrameworkResult> = scores
        .into_iter()
        .map(|(fw, (score, signals))| {
            let confidence = score.clamp(0.0, 1.0);
            let framework = if fw == Framework::KotlinCompose
                && !signals.iter().any(|s| s.contains("Landroidx/compose/"))
            {
                if signals.iter().any(|s| s.contains("Landroid/support/")) {
                    Framework::JavaXmlViews
                } else {
                    Framework::KotlinXmlViews
                }
            } else {
                fw
            };
            FrameworkResult {
                framework,
                confidence,
                signals,
                method: "static",
            }
        })
        .collect();

    if results.is_empty() {
        results.push(FrameworkResult {
            framework: Framework::JavaXmlViews,
            confidence: 0.0,
            signals: vec!["no framework markers found in entries or dex strings".into()],
            method: "static",
        });
        unknowns.push("framework could not be determined from static signals alone".into());
    }

    results.sort_by(|a, b| b.confidence.partial_cmp(&a.confidence).unwrap_or(std::cmp::Ordering::Equal));
    let primary = results
        .first()
        .filter(|r| r.confidence >= 0.3)
        .map(|r| (r.framework, r.confidence));

    DetectionOutput {
        results,
        primary,
        unknowns,
        signals_evaluated,
    }
}

/// Naive substring search (no memchr dependency; dex scan sizes are bounded).
fn contains_substring(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    let n = needle.len();
    hay.windows(n).any(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_dex_markers_score_high() {
        // synthetic dex bytes containing a compose marker
        let dex = b"\x00Landroidx/compose/runtime/Composer\x00".to_vec();
        let out = detect_with_entries(
            &["classes.dex".to_string()],
            &[("classes.dex".to_string(), dex)],
            1,
            &[],
        );
        let r = &out.results[0];
        assert_eq!(r.framework.as_str(), "kotlin_jetpack_compose");
        assert!(r.confidence >= 0.4);
        assert!(r.signals[0].contains("Landroidx/compose/runtime/"));
    }

    #[test]
    fn flutter_entry_markers() {
        let out = detect_with_entries(
            &["lib/arm64-v8a/libflutter.so".to_string()],
            &[],
            0,
            &[("libflutter.so".to_string(), "arm64-v8a".to_string())],
        );
        let r = &out.results[0];
        assert_eq!(r.framework.as_str(), "flutter");
        assert!(r.confidence >= 0.9);
    }

    #[test]
    fn kotlin_without_compose_is_xml_views() {
        let dex = b"Lkotlin/jvm/internal/Intrinsics".to_vec();
        let out = detect_with_entries(
            &["classes.dex".to_string()],
            &[("classes.dex".to_string(), dex)],
            1,
            &[],
        );
        let r = &out.results[0];
        assert_eq!(r.framework.as_str(), "kotlin_xml_views");
    }

    #[test]
    fn no_markers_unknown() {
        let out = detect_with_entries(&["AndroidManifest.xml".to_string()], &[], 1, &[]);
        assert!(out.primary.is_none());
        assert!(!out.unknowns.is_empty());
    }

    #[test]
    fn react_native_bundle() {
        let out = detect_with_entries(
            &["assets/index.android.bundle".to_string()],
            &[],
            1,
            &[],
        );
        assert_eq!(out.results[0].framework.as_str(), "react_native");
    }
}
