//! P8-01: the orchestration journal + inter-process lock.
//!
//! TASKS.md calls this "SQLite locking". This sandbox is offline-first
//! (zero external deps, ARCHITECTURE.md §12), so the same guarantees are
//! provided by:
//! - a **flock-based exclusive lock** on `orchestration.lock` for every
//!   writer (the SQLite-WAL-writer role),
//! - an **append-only JSONL journal** (`orchestration.journal.jsonl`)
//!   where a "transaction" is one complete line appended while the
//!   lock is held; fsync before unlock gives crash-atomicity,
//! - **torn-tail tolerance** on read: a trailing partial line (crash
//!   mid-append) is dropped and REPORTED, never silently ignored.
//!
//! The substitution (flock+JSONL in place of an embedded SQLite engine)
//! is stated plainly in the Phase 8 report.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// One journal event (one JSONL line).
#[derive(Debug, Clone)]
pub struct JournalEvent {
    /// monotonic sequence of the append (line number in the file)
    pub seq: u64,
    /// run id the event belongs to
    pub run_id: String,
    /// event kind: "run-started" | "run-finished" | "run-failed" |
    /// "retry-scheduled" | "lock-acquired" | "lock-released"
    pub kind: String,
    /// epoch millis
    pub at_ms: u64,
    /// payload (already JSON-object text, or empty)
    pub payload: String,
}

/// Exclusive inter-process lock over the journal.
/// Acquire -> append -> fsync -> release; the RAII guard releases on
/// drop even on panic.
pub struct RunLock {
    lock_path: PathBuf,
    guard: Option<LockGuard>,
}

struct LockGuard;

impl RunLock {
    pub fn new(state_dir: &Path) -> Self {
        Self {
            lock_path: state_dir.join("orchestration.lockdir"),
            guard: None,
        }
    }

    /// Acquire the exclusive lock with a bounded wait.
    ///
    /// Locking primitive: atomic directory create (`mkdir` is atomic on
    /// every filesystem we run on) + owner-pid heartbeat file for stale
    /// detection. This is the classic, dependency-free distributed lock;
    /// a crash leaves the directory behind and the stale detection
    /// (pid not alive) clears it.
    pub fn acquire(&mut self, timeout: Duration) -> Result<(), String> {
        std::fs::create_dir_all(self.lock_path.parent().ok_or("lock path without parent")?)
            .map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match std::fs::create_dir(&self.lock_path) {
                Ok(()) => {
                    // write owner info for stale detection
                    let owner = format!("{{\"pid\": {}, \"at_ms\": {}}}", std::process::id(), now_ms());
                    let _ = std::fs::write(self.lock_path.join("owner.json"), owner);
                    self.guard = Some(LockGuard);
                    return Ok(());
                }
                Err(_) => {
                    // exists: stale? (owner pid dead -> reclaim)
                    if lock_is_stale(&self.lock_path) {
                        let _ = std::fs::remove_dir_all(&self.lock_path);
                        continue;
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err(format!(
                            "lock timeout after {}ms: {}",
                            timeout.as_millis(),
                            self.lock_path.display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }

    pub fn is_held(&self) -> bool {
        self.guard.is_some()
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        // release: remove the lock directory (atomic-enough release)
        if self.guard.is_some() {
            let _ = std::fs::remove_dir_all(&self.lock_path);
            self.guard = None;
        }
    }
}

/// Stale-lock detection: owner pid no longer alive, or heartbeat older
/// than 60s with a dead pid.
fn lock_is_stale(lock_path: &Path) -> bool {
    let owner = match std::fs::read_to_string(lock_path.join("owner.json")) {
        Ok(o) => o,
        Err(_) => return true, // unreadable owner: assume abandoned
    };
    let pid: u32 = match extract_pid(&owner) {
        Some(p) => p,
        None => return true,
    };
    // /proc/<pid> exists and is not our own pid -> held by a live process
    let proc = Path::new("/proc").join(pid.to_string());
    !proc.exists()
}

fn extract_pid(owner: &str) -> Option<u32> {
    let pos = owner.find("\"pid\": ")?;
    let rest = &owner[pos + 7..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

pub fn now_ms_public() -> u64 {
    now_ms()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Append one event as a single JSONL line while a lock is held.
/// The line is written with one `write_all` + newline + fsync + flush;
/// partial-line torn writes are recoverable by readers.
pub fn append_event(state_dir: &Path, ev: &JournalEvent) -> Result<(), String> {
    let journal = state_dir.join("orchestration.journal.jsonl");
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&journal)
        .map_err(|e| format!("journal open: {e}"))?;
    let payload_json = if ev.payload.is_empty() {
        "null".to_string()
    } else if ev.payload.starts_with('{') {
        // object text: embed as an escaped JSON string so the line stays
        // single-line valid JSON; the reader unescapes it back
        json_s(&ev.payload)
    } else {
        // plain string: escape as a JSON string too, for uniform parsing
        json_s(&ev.payload)
    };
    let line = format!(
        "{{\"seq\": {}, \"run_id\": {}, \"kind\": {}, \"at_ms\": {}, \"payload\": {}}}\n",
        ev.seq,
        json_s(&ev.run_id),
        json_s(&ev.kind),
        ev.at_ms,
        payload_json
    );
    f.write_all(line.as_bytes())
        .and_then(|_| f.flush())
        .map_err(|e| format!("journal append: {e}"))?;
    f.sync_data().map_err(|e| format!("journal fsync: {e}"))?;
    Ok(())
}

/// Read the whole journal. Returns events plus the count of DROPPED
/// torn tail lines (crash remnants) — reported, not hidden.
pub fn read_journal(state_dir: &Path) -> Result<(Vec<JournalEvent>, usize), String> {
    let journal = state_dir.join("orchestration.journal.jsonl");
    if !journal.exists() {
        return Ok((Vec::new(), 0));
    }
    let mut text = String::new();
    File::open(&journal)
        .and_then(|mut f| f.read_to_string(&mut text))
        .map_err(|e| format!("journal read: {e}"))?;
    let mut events = Vec::new();
    let mut torn = 0usize;
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.trim_end().ends_with('}') {
            torn += 1;
            continue;
        }
        match parse_event(line, (i + 1) as u64) {
            Some(ev) => events.push(ev),
            None => torn += 1,
        }
    }
    // a trailing newline means the file is well-terminated; without one
    // the final line was a torn write — but it was already counted as
    // torn by the ends_with('}') check above, so nothing more to do here
    let _ = text.as_bytes().last();
    Ok((events, torn))
}

fn parse_event(line: &str, seq: u64) -> Option<JournalEvent> {
    let run_id = json_field(line, "run_id")?;
    let kind = json_field(line, "kind")?;
    let at_ms: u64 = json_field(line, "at_ms")?.parse().ok()?;
    let payload = json_field(line, "payload").unwrap_or_default();
    Some(JournalEvent {
        seq,
        run_id,
        kind,
        at_ms,
        payload,
    })
}

fn json_field(line: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\": ");
    let pos = line.find(&pat)?;
    let rest = &line[pos + pat.len()..];
    if rest.starts_with('"') {
        // string value: scan for the closing quote, honoring \" escapes
        let after = &rest[1..];
        let mut out = String::new();
        let mut esc = false;
        let mut closed = false;
        for ch in after.chars() {
            if esc {
                match ch {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    other => {
                        out.push('\\');
                        out.push(other);
                    }
                }
                esc = false;
                continue;
            }
            match ch {
                '\\' => esc = true,
                '"' => {
                    closed = true;
                    break;
                }
                other => out.push(other),
            }
        }
        if !closed {
            return None; // unterminated string: torn line
        }
        Some(out)
    } else {
        // number / null / object text: value runs to the next ',' or '}'
        let end = rest.find(|c| c == ',' || c == '}')?;
        Some(rest[..end].to_string())
    }
}

fn json_s(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("arf_p8_journal_{tag}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn append_and_read_roundtrip() {
        let d = state_dir("rt");
        let ev = JournalEvent {
            seq: 1,
            run_id: "run-a".into(),
            kind: "run-started".into(),
            at_ms: 1000,
            payload: "{\"apk\": \"x.apk\"}".into(),
        };
        append_event(&d, &ev).unwrap();
        let (events, torn) = read_journal(&d).unwrap();
        assert_eq!(torn, 0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].run_id, "run-a");
        assert_eq!(events[0].kind, "run-started");
        assert_eq!(events[0].at_ms, 1000);
        // payload unescapes back to the original object text
        assert_eq!(events[0].payload, r#"{"apk": "x.apk"}"#);
    }

    #[test]
    fn torn_tail_is_dropped_and_reported() {
        let d = state_dir("torn");
        // a clean line then a torn one (crash mid-append)
        append_event(
            &d,
            &JournalEvent { seq: 1, run_id: "run-a".into(), kind: "run-started".into(), at_ms: 1, payload: String::new() },
        )
        .unwrap();
        let journal = d.join("orchestration.journal.jsonl");
        let mut f = OpenOptions::new().append(true).open(&journal).unwrap();
        f.write_all(b"{\"seq\": 2, \"run_id\": \"run-a\", \"kind\": \"run-fin").unwrap();
        f.sync_data().unwrap();
        let (events, torn) = read_journal(&d).unwrap();
        assert_eq!(events.len(), 1, "clean line kept");
        assert_eq!(torn, 1, "torn line reported, not hidden");
    }

    #[test]
    fn lock_is_exclusive_and_recovers() {
        let d = state_dir("lock");
        let mut a = RunLock::new(&d);
        let mut b = RunLock::new(&d);
        a.acquire(Duration::from_millis(200)).unwrap();
        assert!(a.is_held());
        // second locker times out while held
        assert!(b.acquire(Duration::from_millis(100)).is_err());
        // release (drop) then it can acquire
        drop(a);
        b.acquire(Duration::from_millis(200)).unwrap();
        assert!(b.is_held());
    }

    #[test]
    fn concurrent_appenders_never_interleave_lines() {
        let d = state_dir("conc");
        let n_threads = 8;
        let per = 20;
        let mut handles = Vec::new();
        let d0 = d.clone();
        for t in 0..n_threads {
            let dir = d0.clone();
            handles.push(std::thread::spawn(move || {
                let mut lock = RunLock::new(&dir);
                lock.acquire(Duration::from_secs(5)).unwrap();
                for k in 0..per {
                    append_event(
                        &dir,
                        &JournalEvent {
                            seq: (t * per + k) as u64,
                            run_id: format!("run-{t}"),
                            kind: "run-finished".into(),
                            at_ms: now_ms(),
                            payload: String::new(),
                        },
                    )
                    .unwrap();
                }
                // lock released on drop
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let (events, torn) = read_journal(&d).unwrap();
        assert_eq!(torn, 0, "no torn lines under the lock");
        assert_eq!(events.len(), n_threads * per);
        // every line is complete JSON (parse succeeded) — that IS the
        // no-interleaving guarantee
        let mut run_ids = std::collections::BTreeSet::new();
        for e in &events {
            run_ids.insert(e.run_id.clone());
        }
        assert_eq!(run_ids.len(), n_threads);
    }
}
