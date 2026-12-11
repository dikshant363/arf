//! P3-02: parse decompiled `.java` sources into structured facts.
//!
//! Line-oriented, defensive parsing: jadx output shape is known for the
//! constructs we care about (package, class decl, superclass, fields,
//! method sigs, intent calls, string constants). Anything unrecognized is
//! skipped, never panics; gaps become Unknowns (P3-03) at report level.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One decompiled class as structured facts.
#[derive(Debug, Default, Clone)]
pub struct ClassInfo {
    pub name: String,            // dev.arf.fixture.notes.MainActivity
    pub superclass: String,      // android.app.Activity
    pub package: String,
    pub source_file: PathBuf,    // where these facts came from
    pub fields: Vec<(String, String)>,      // (name, type) declared fields
    pub string_constants: Vec<(String, String)>, // (field name, literal value)
    pub methods: Vec<String>,   // declared method names
    pub starts_activities: Vec<String>,     // Intent(this, X.class) targets
    pub method_starts_activities: Vec<(String, String)>, // (method, target) precise attribution
    pub intent_extras_read: Vec<String>,   // getStringExtra("...") keys
    pub intent_extras_written: Vec<String>, // putExtra("...") keys
    pub referenced_types: Vec<String>,      // imports + body type refs
    pub uses_compose: bool,
    pub jadx_comments: Vec<String>,        // /* JADX WARN: ... */ notices
}

/// The whole scan result.
#[derive(Debug, Default)]
pub struct SourcesScan {
    pub classes: BTreeMap<String, ClassInfo>,
    pub parse_notes: Vec<String>,
}

impl SourcesScan {
    /// Classes that extend android Activity/Fragment families.
    pub fn activities(&self) -> Vec<&ClassInfo> {
        self.classes
            .values()
            .filter(|c| is_activity_super(&c.superclass))
            .collect()
    }

    /// Data-layer candidates: plain classes in *.data / *entity / *repo
    /// packages, or named *Repository / *Dao / *Entity / *Model.
    pub fn data_layer(&self) -> Vec<&ClassInfo> {
        self.classes
            .values()
            .filter(|c| {
                (c.package.ends_with(".data") || c.package.ends_with(".repository"))
                    || c.name.ends_with("Repository")
                    || c.name.ends_with("Dao")
                    || c.name.ends_with("Entity")
                    || c.name.ends_with("Model")
            })
            .collect()
    }

    /// Navigation constants: static final String fields whose value looks
    /// like a route (contains '/' or matches [a-z-]+ path shape).
    pub fn route_constants(&self) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        for c in self.classes.values() {
            for (field, value) in &c.string_constants {
                if looks_like_route(value) {
                    out.push((c.name.clone(), field.clone(), value.clone()));
                }
            }
        }
        out
    }

    /// Intent transitions with method attribution: (from, to, method).
    pub fn method_transitions(&self) -> Vec<(String, String, String)> {
        self.classes
            .values()
            .flat_map(|c| {
                c.method_starts_activities
                    .iter()
                    .map(move |(m, t)| (c.name.clone(), t.clone(), m.clone()))
            })
            .collect()
    }

    /// Intent transitions: A starts B (from starts_activities).
    pub fn transitions(&self) -> Vec<(String, String)> {
        self.classes
            .values()
            .flat_map(|c| {
                c.starts_activities
                    .iter()
                    .map(move |t| (c.name.clone(), t.clone()))
            })
            .collect()
    }
}

fn is_activity_super(s: &str) -> bool {
    s == "android.app.Activity"
        || s == "android.support.v7.app.AppCompatActivity"
        || s == "androidx.appcompat.app.AppCompatActivity"
        || s.ends_with(".Activity")
        || s.ends_with("Activity")
}

fn looks_like_route(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 64
        && v.chars().all(|c| c.is_ascii_lowercase() || c == '/' || c == '-' || c == '_' || c.is_ascii_digit())
        && (v.contains('/') || v.contains('-'))
        && !v.contains(' ')
}

/// Scan a jadx `sources/` tree.
pub fn scan_sources(sources_dir: &Path) -> SourcesScan {
    let mut scan = SourcesScan::default();
    let mut files = Vec::new();
    let mut stack = vec![sources_dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().map(|x| x == "java").unwrap_or(false) {
                    files.push(p);
                }
            }
        }
    }
    files.sort();
    for f in files {
        if let Ok(text) = std::fs::read_to_string(&f) {
            let ci = parse_java(&f, &text);
            scan.classes.insert(ci.name.clone(), ci);
        } else {
            scan.parse_notes.push(format!("unreadable source: {}", f.display()));
        }
    }
    scan
}

/// Parse one decompiled java file into ClassInfo.
pub fn parse_java(path: &Path, text: &str) -> ClassInfo {
    let mut ci = ClassInfo {
        source_file: path.to_path_buf(),
        ..Default::default()
    };

    // current method context: methods open with `... name(args) {` lines;
    // we remember the most recent method header seen before an Intent line
    let mut current_method = String::new();
    for line in text.lines() {
        let t = line.trim();

        // package declaration
        if let Some(rest) = t.strip_prefix("package ") {
            ci.package = rest.trim_end_matches(';').to_string();
        }

        // class declaration (any modifiers): public [final|abstract] class X extends Y
        else if t.contains(" class ") && t.ends_with("{") {
            parse_class_decl(t, &mut ci);
            current_method.clear();
        } else if t.starts_with("public static final String ") || t.starts_pub_str() {
            // `public static final String ROUTE_DETAIL = "notes/detail";`
            if let Some((field, value)) = parse_string_const(t) {
                ci.string_constants.push((field, value));
            }
        } else if t.starts_with("public final String ") {
            if let Some((field, _)) = parse_field_decl(t) {
                ci.fields.push((field, "java.lang.String".into()));
            }
        } else if t.starts_with("public final int ") {
            if let Some((field, _)) = parse_field_decl(t) {
                ci.fields.push((field, "int".into()));
            }
        } else if t.starts_with("public static boolean ")
            || t.starts_with("public static ")
        {
            // methods and static members below handle most; keep field catch
            if t.contains('(') {
                push_method(t, &mut ci);
            }
        } else if t.contains('(')
            && t.ends_with('{')
            && !t.contains(" class ")
            && t.split('(').next().map(|h| h.split_whitespace().count() >= 2).unwrap_or(false)
        {
            // any visibility: "protected void onCreate(Bundle bundle) {"
            push_method(t, &mut ci);
            if let Some(name) = method_name(t) {
                current_method = name;
            }
        }

        // Intent navigation: new Intent(this, (Class<?>) X.class) / X.class)
        if t.contains("new Intent(") {
            for target in extract_intent_class(t) {
                ci.starts_activities.push(target.clone());
                ci.method_starts_activities
                    .push((current_method.clone(), target));
            }
        }

        // putExtra("key", ...) — extras written
        if t.contains(".putExtra(") {
            for key in extract_quoted_before(t, "putExtra") {
                ci.intent_extras_written.push(key);
            }
        }

        // getStringExtra("key") / getIntExtra("key") — extras read
        if t.contains("getStringExtra(") || t.contains("getIntExtra(") {
            for key in extract_quoted_before(t, "Extra(") {
                ci.intent_extras_read.push(key);
            }
        }

        // startActivity/ startIntentSender
        if t.contains(".startActivity(") {
            // covered by intent extraction
        }

        // compose markers
        if t.contains("androidx.compose") || t.contains("Composer") {
            ci.uses_compose = true;
        }

        // jadx notices
        if t.contains("JADX WARN") || t.contains("JADX ERROR") {
            if ci.jadx_comments.len() < 20 {
                ci.jadx_comments.push(t.trim_start_matches("/*").trim().to_string());
            }
        }
    }

    // referenced types from imports
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("import ") {
            let ty = rest.trim_end_matches(';').to_string();
            if !ty.is_empty() {
                ci.referenced_types.push(ty);
            }
        }
    }

    ci
}

trait StrExt {
    fn starts_pub_str(&self) -> bool;
}
impl StrExt for str {
    fn starts_pub_str(&self) -> bool {
        self.starts_with("public static final String ")
    }
}

fn parse_class_decl(t: &str, ci: &mut ClassInfo) {
    // "public class MainActivity extends Activity {"
    // "public final class Note {" / "public abstract class Foo extends Bar {"
    let head = t.split('{').next().unwrap_or("").trim();
    let after_class = head.split(" class ").nth(1).unwrap_or("");
    let name_part = after_class.split_whitespace().next().unwrap_or("");
    if !name_part.is_empty() {
        ci.name = if ci.package.is_empty() {
            name_part.to_string()
        } else {
            format!("{}.{}", ci.package, name_part)
        };
    }
    if let Some(ext) = head.split("extends ").nth(1) {
        ci.superclass = ext.split_whitespace().next().unwrap_or("").to_string();
    }
}

fn parse_string_const(t: &str) -> Option<(String, String)> {
    // public static final String ROUTE_DETAIL = "notes/detail";
    let eq = t.find('=')?;
    let field = t[..eq].trim().rsplit(' ').next()?.trim().to_string();
    let rest = t[eq + 1..].trim();
    let v = rest.trim_start_matches('"');
    let end = v.find('"')?;
    Some((field, v[..end].to_string()))
}

fn parse_field_decl(t: &str) -> Option<(String, String)> {
    // "public final String body;"
    let semi = t.find(';')?;
    let head = &t[..semi];
    let field = head.rsplit(' ').next()?.trim().to_string();
    let ty = head
        .trim_start_matches("public final ")
        .split_whitespace()
        .next()?
        .to_string();
    Some((field, ty))
}

/// The bare method name from a header line.
fn method_name(t: &str) -> Option<String> {
    let head = t.split('(').next().unwrap_or("");
    let name = head.rsplit(' ').next()?.trim();
    if name.is_empty() || name == "class" {
        None
    } else {
        Some(name.to_string())
    }
}

fn push_method(t: &str, ci: &mut ClassInfo) {
    // "public static boolean deleteNote(int i) {"
    let head = t.split('(').next().unwrap_or("");
    if let Some(name) = head.rsplit(' ').next() {
        let name = name.trim();
        if !name.is_empty() && name != "class" {
            ci.methods.push(name.to_string());
        }
    }
}

fn extract_intent_class(t: &str) -> Vec<String> {
    // patterns: new Intent(this, (Class<?>) NoteDetailActivity.class);
    //          new Intent(this, NoteDetailActivity.class);
    let mut out = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find(".class") {
        let before = &rest[..i];
        // walk back over spaces/casts
        let mut id_end = before.len();
        let b = before.as_bytes();
        while id_end > 0
            && (b[id_end - 1].is_ascii_alphanumeric() || b[id_end - 1] == b'_' || b[id_end - 1] == b'.' || b[id_end - 1] == b'?' || b[id_end - 1] == b')' || b[id_end-1] == b'>')
        {
            if b[id_end - 1] == b' ' {
                // allow one space before identifier
                break;
            }
            id_end -= 1;
        }
        let seg = &before[id_end..];
        let start = seg
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map(|p| p + 1)
            .unwrap_or(0);
        let name = &seg[start..];
        if !name.is_empty() && name != "Class" {
            out.push(name.to_string());
        }
        rest = &rest[i + 6..];
    }
    out.dedup();
    out
}

fn extract_quoted_before<'a>(t: &'a str, method: &str) -> Vec<String> {
    // putExtra("note_id", ...) — first quoted arg
    let mut out = Vec::new();
    let mut rest = t;
    while let Some(p) = rest.find(method) {
        let after = &rest[p..];
        if let Some(q1) = after.find('"') {
            if let Some(len) = after[q1 + 1..].find('"') {
                out.push(after[q1 + 1..q1 + 1 + len].to_string());
            }
        }
        rest = &rest[p + method.len()..];
    }
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = r#"
package dev.arf.fixture.notes;

import android.app.Activity;
import android.content.Intent;
import dev.arf.fixture.notes.data.Note;
import dev.arf.fixture.notes.data.NoteRepository;

public class MainActivity extends Activity {
    public static final String ROUTE_DETAIL = "notes/detail";

    protected void onCreate(Bundle bundle) {
        super.onCreate(bundle);
        setContentView(1);
        openDetail(NoteRepository.loadNote(NoteRepository.loadNotes()));
    }

    public void openDetail(Note note) {
        Intent intent = new Intent(this, (Class<?>) NoteDetailActivity.class);
        intent.putExtra("note_id", (String) note);
        startActivity(intent);
    }
}
"#;

    const REPO: &str = r#"
package dev.arf.fixture.notes.data;

public final class NoteRepository {
    public static Note loadNote(int i) {
        return new Note(42, "Loaded", "Body");
    }
    public static List loadNotes() {
        return null;
    }
    public static boolean saveNote(Note note) {
        return true;
    }
}
"#;

    const DETAIL: &str = r#"
package dev.arf.fixture.notes;

public class NoteDetailActivity extends Activity {
    protected void onCreate(Bundle bundle) {
        getIntent().getStringExtra("note_id");
    }
}
"#;

    #[test]
    fn parses_main_activity_facts() {
        let ci = parse_java(Path::new("/x/MainActivity.java"), MAIN);
        assert_eq!(ci.package, "dev.arf.fixture.notes");
        assert_eq!(ci.name, "dev.arf.fixture.notes.MainActivity");
        assert_eq!(ci.superclass, "Activity");
        assert_eq!(
            ci.string_constants,
            vec![("ROUTE_DETAIL".to_string(), "notes/detail".to_string())]
        );
        assert!(ci.methods.contains(&"openDetail".to_string()));
        assert!(ci.methods.contains(&"onCreate".to_string()));
        assert_eq!(ci.starts_activities, vec!["NoteDetailActivity".to_string()]);
        assert_eq!(ci.intent_extras_written, vec!["note_id".to_string()]);
        assert!(ci.referenced_types.contains(&"dev.arf.fixture.notes.data.Note".to_string()));
    }

    #[test]
    fn parses_detail_extras_read() {
        let ci = parse_java(Path::new("/x/NoteDetailActivity.java"), DETAIL);
        assert_eq!(ci.intent_extras_read, vec!["note_id".to_string()]);
    }

    #[test]
    fn parses_repository() {
        let ci = parse_java(Path::new("/x/NoteRepository.java"), REPO);
        assert_eq!(ci.name, "dev.arf.fixture.notes.data.NoteRepository");
        for m in ["loadNote", "loadNotes", "saveNote"] {
            assert!(ci.methods.contains(&m.to_string()), "missing {m}");
        }
    }

    #[test]
    fn scan_aggregates_navigation() {
        let dir = std::env::temp_dir().join("arf_scan_test_srcs");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dev/arf/fixture/notes")).unwrap();
        std::fs::create_dir_all(dir.join("dev/arf/fixture/notes/data")).unwrap();
        std::fs::write(dir.join("dev/arf/fixture/notes/MainActivity.java"), MAIN).unwrap();
        std::fs::write(dir.join("dev/arf/fixture/notes/NoteDetailActivity.java"), DETAIL).unwrap();
        std::fs::write(dir.join("dev/arf/fixture/notes/data/NoteRepository.java"), REPO).unwrap();

        let scan = scan_sources(&dir);
        assert_eq!(scan.classes.len(), 3);
        assert_eq!(scan.activities().len(), 2);
        assert_eq!(scan.data_layer().len(), 1);
        assert_eq!(
            scan.route_constants(),
            vec![("dev.arf.fixture.notes.MainActivity".into(), "ROUTE_DETAIL".into(), "notes/detail".into())]
        );
        assert_eq!(scan.transitions().len(), 1);
    }

    #[test]
    fn route_shape_detection() {
        assert!(looks_like_route("notes/detail"));
        assert!(looks_like_route("main-list"));
        assert!(!looks_like_route("note_id"));
        assert!(!looks_like_route("Note Detail"));
        assert!(!looks_like_route(""));
    }
}
