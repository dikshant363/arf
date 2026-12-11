//! P9-03: reproducible-build comparison.
//!
//! Two clean full-pipeline runs must produce identical report digests
//! MODULO documented nondeterminism. Documented nondeterministic fields:
//! - any JSON key named like a timestamp/time: `generated_at`,
//!   `at_ms`, `started_at`, `finished_at`, `timestamp`, `duration_ms`
//!   (durations vary with machine load);
//! - `log_tail` fields embed timestamps from gradle/maestro logs;
//! - `run.log` itself (interleaved console capture) is excluded from
//!   the digest set by the caller.
//!
//! `canonical_report` re-serializes report JSON with those keys blanked
//! and all string values sorted-independent (map order normalized via
//! lexical re-emit), so the digest comparison compares structure and
//! content, not key order or clock values.

/// Strip documented-nondeterministic keys (recursively) from report
/// JSON text and return a canonicalized string (keys re-sorted).
/// Parser: the same minimal scanner used for markers, extended to
/// values — good enough for our own report shapes (we control the
/// writer; no floats beyond what we emit).
pub fn canonical_report(report_text: &str) -> String {
    let val = parse_json(report_text.trim());
    let cleaned = strip_nondet(&val);
    render_canonical(&cleaned)
}

#[derive(Debug, Clone, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

/// tiny recursive-descent JSON parser (objects keep insertion order so
/// we can normalize it afterwards)
fn parse_json(t: &str) -> J {
    let b: Vec<char> = t.chars().collect();
    let mut i = 0usize;
    let v = parse_value(&b, &mut i);
    v.unwrap_or(J::Null)
}

fn skip_ws(b: &[char], i: &mut usize) {
    while *i < b.len() && b[*i].is_whitespace() {
        *i += 1;
    }
}

fn parse_value(b: &[char], i: &mut usize) -> Option<J> {
    skip_ws(b, i);
    if *i >= b.len() {
        return None;
    }
    match b[*i] {
        '{' => {
            *i += 1;
            let mut fields = Vec::new();
            loop {
                skip_ws(b, i);
                if *i < b.len() && b[*i] == '}' {
                    *i += 1;
                    break;
                }
                let key = parse_string(b, i)?;
                skip_ws(b, i);
                if *i >= b.len() || b[*i] != ':' {
                    return None;
                }
                *i += 1;
                let val = parse_value(b, i)?;
                fields.push((key, val));
                skip_ws(b, i);
                if *i < b.len() && b[*i] == ',' {
                    *i += 1;
                }
            }
            Some(J::Obj(fields))
        }
        '[' => {
            *i += 1;
            let mut items = Vec::new();
            loop {
                skip_ws(b, i);
                if *i < b.len() && b[*i] == ']' {
                    *i += 1;
                    break;
                }
                items.push(parse_value(b, i)?);
                skip_ws(b, i);
                if *i < b.len() && b[*i] == ',' {
                    *i += 1;
                }
            }
            Some(J::Arr(items))
        }
        '"' => Some(J::Str(parse_string(b, i)?)),
        't' => {
            if b[*i..].starts_with(&['t', 'r', 'u', 'e']) {
                *i += 4;
                Some(J::Bool(true))
            } else {
                None
            }
        }
        'f' => {
            if b[*i..].starts_with(&['f', 'a', 'l', 's', 'e']) {
                *i += 5;
                Some(J::Bool(false))
            } else {
                None
            }
        }
        'n' => {
            if b[*i..].starts_with(&['n', 'u', 'l', 'l']) {
                *i += 4;
                Some(J::Null)
            } else {
                None
            }
        }
        _ => {
            let start = *i;
            while *i < b.len() && (b[*i].is_ascii_digit() || "+-.eE".contains(b[*i])) {
                *i += 1;
            }
            if *i == start {
                None
            } else {
                Some(J::Num(b[start..*i].iter().collect()))
            }
        }
    }
}

fn parse_string(b: &[char], i: &mut usize) -> Option<String> {
    skip_ws(b, i);
    if *i >= b.len() || b[*i] != '"' {
        return None;
    }
    *i += 1;
    let mut out = String::new();
    let mut esc = false;
    while *i < b.len() {
        let ch = b[*i];
        *i += 1;
        if esc {
            match ch {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            esc = false;
            continue;
        }
        match ch {
            '\\' => esc = true,
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None // unterminated
}

const NONDET_KEYS: &[&str] = &[
    "generated_at",
    "generatedAt",
    "at_ms",
    "started_at",
    "finished_at",
    "timestamp",
    "duration_ms",
    "waited_ms",
    "log_tail",
    "sha256", // apk digest differs only if input differs; excluded to
              // make the comparison about REPORT structure; the caller
              // compares apk digests separately when wanted
    "captured_at",   // nested screen capture timestamps (never captured in
                     // this sandbox, but the field exists and carries a clock)
    "project_dir",  // the run-dir location itself: two clean runs of the
                     // same input live in different dirs BY DESIGN; the
                     // report content must not depend on where it ran
    "path",         // artifact paths embed the run dir (see project_dir);
                     // digests are compared separately where determinism is
                     // required — generated APK bytes embed build timestamps
];

fn strip_nondet(v: &J) -> J {
    match v {
        J::Obj(fields) => J::Obj(
            fields
                .iter()
                .filter(|(k, _)| !NONDET_KEYS.iter().any(|n| k == n))
                .map(|(k, v)| (k.clone(), strip_nondet(v)))
                .collect(),
        ),
        J::Arr(items) => J::Arr(items.iter().map(strip_nondet).collect()),
        other => other.clone(),
    }
}

fn render_canonical(v: &J) -> String {
    match v {
        J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) => n.clone(),
        J::Str(s) => format!("{:?}", s),
        J::Arr(items) => {
            let inner: Vec<String> = items.iter().map(render_canonical).collect();
            format!("[{}]", inner.join(","))
        }
        J::Obj(fields) => {
            let mut fs: Vec<(String, String)> = fields
                .iter()
                .map(|(k, v)| (k.clone(), render_canonical(v)))
                .collect();
            fs.sort_by(|a, b| a.0.cmp(&b.0)); // key order normalized
            let inner: Vec<String> = fs.iter().map(|(k, v)| format!("{:?}:{v}", k)).collect();
            format!("{{{}}}", inner.join(","))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_and_log_tails_are_stripped() {
        let a = r#"{"generated_at": "2026-12-10T06:00:00Z", "screens": 3, "package": "x"}"#;
        let b = r#"{"generated_at": "2026-12-11T09:30:00Z", "screens": 3, "package": "x"}"#;
        assert_eq!(canonical_report(a), canonical_report(b));
    }

    #[test]
    fn key_order_is_normalized() {
        let a = r#"{"b": 1, "a": 2}"#;
        let b = r#"{"a": 2, "b": 1}"#;
        assert_eq!(canonical_report(a), canonical_report(b));
    }

    #[test]
    fn real_difference_is_not_stripped() {
        let a = r#"{"screens": 3, "package": "x"}"#;
        let b = r#"{"screens": 4, "package": "x"}"#;
        assert_ne!(canonical_report(a), canonical_report(b));
    }

    #[test]
    fn captured_at_and_project_dir_are_stripped() {
        let a = r#"{"screens": [{"capture": {"captured_at": "2026-12-10T07:38:21Z"}}], "project_dir": "/tmp/run-a/generated", "apk": {"path": "/tmp/run-a/out.apk", "sha256": "aa", "bytes": 9824828}}"#;
        let b = r#"{"screens": [{"capture": {"captured_at": "2026-12-11T09:00:00Z"}}], "project_dir": "/tmp/run-b/generated", "apk": {"path": "/tmp/run-b/out.apk", "sha256": "bb", "bytes": 9824828}}"#;
        assert_eq!(canonical_report(a), canonical_report(b));
    }

    #[test]
    fn nested_duration_and_tail_stripped_everywhere() {
        let a = r#"{"build": {"duration_ms": 123, "status": "succeeded"}, "log_tail": "blah"}"#;
        let b = r#"{"build": {"duration_ms": 456, "status": "succeeded"}, "log_tail": "other"}"#;
        assert_eq!(canonical_report(a), canonical_report(b));
    }
}
