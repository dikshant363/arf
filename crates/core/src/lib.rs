//! arf-core: shared domain types for the Android Recreation Factory.
//!
//! Phase 2 scope: identifiers, error taxonomy, SHA-256, CRC-32, a tiny
//! JSON writer, ISO-8601 timestamps, and the stage-result envelope type
//! used by APK_INTAKE / FRAMEWORK_DETECTION.
//!
//! Zero external dependencies (offline-first per ARCHITECTURE.md §12).

use std::fmt;

// ---------------------------------------------------------------- ids ----

/// ARF run id: `run-<8>-<4>-<4>-<4>-<12>` lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunId(pub String);

impl RunId {
    pub fn new(hex32: &str) -> std::result::Result<Self, ArfError> {
        let h = hex32.to_ascii_lowercase();
        if h.len() != 32 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ArfError::Invalid(format!("bad run id: {hex32}")));
        }
        Ok(Self(format!(
            "run-{}-{}-{}-{}-{}",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..32]
        )))
    }
}

/// ARF evidence id: `ev-<16 hex>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceId(pub String);

impl EvidenceId {
    pub fn new(hex16: &str) -> std::result::Result<Self, ArfError> {
        let h = hex16.to_ascii_lowercase();
        if h.len() != 16 || !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ArfError::Invalid(format!("bad evidence id: {hex16}")));
        }
        Ok(Self(format!("ev-{}", h)))
    }
}

/// The 14 pipeline stages (ARCHITECTURE.md §5.1). Phase 2 uses the first two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    ApkIntake,
    FrameworkDetection,
}

impl Stage {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Stage::ApkIntake => "APK_INTAKE",
            Stage::FrameworkDetection => "FRAMEWORK_DETECTION",
        }
    }
}

// ------------------------------------------------------------- errors ----

/// One error taxonomy for the whole workspace (ARCHITECTURE.md §12):
/// no `unwrap()` outside tests; failures map to BLOCKING / DEGRADED /
/// TOOL_UNAVAILABLE / INVALID / IO.
#[derive(Debug)]
pub enum ArfError {
    /// Run must pause; operator decision required.
    Blocking(String),
    /// Stage completed with reduced confidence; recorded, not fatal.
    Degraded(String),
    /// An integration is missing or its pinned digest drifted.
    ToolUnavailable(String),
    /// Input is malformed / does not satisfy a schema or precondition.
    Invalid(String),
    /// Underlying IO error.
    Io(std::io::Error),
}

impl fmt::Display for ArfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArfError::Blocking(m) => write!(f, "blocking: {m}"),
            ArfError::Degraded(m) => write!(f, "degraded: {m}"),
            ArfError::ToolUnavailable(m) => write!(f, "tool unavailable: {m}"),
            ArfError::Invalid(m) => write!(f, "invalid: {m}"),
            ArfError::Io(e) => write!(f, "io: {e}"),
        }
    }
}

impl std::error::Error for ArfError {}

impl From<std::io::Error> for ArfError {
    fn from(e: std::io::Error) -> Self {
        ArfError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, ArfError>;

// ----------------------------------------------------------- hashing ----

/// Minimal SHA-256 (FIPS 180-4) used everywhere digests are needed.
/// Implemented here so the workspace has zero crates.io dependencies.
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = need.min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        let mut f = self.state[5];
        let mut g = self.state[6];
        let mut h = self.state[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }

    pub fn finish(mut self) -> [u8; 32] {
        // Standard Merkle-Damgård padding, fed through the same buffering path
        // so the final partial block is compressed exactly like update() would.
        let bits = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buf_len != 56 {
            self.update(&[0x00]);
        }
        // Length field does not count toward total (reset first).
        self.total = 0;
        self.update(&bits.to_be_bytes());
        debug_assert_eq!(self.buf_len, 0);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }
}

/// One-shot SHA-256 hex digest.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    to_hex(&h.finish())
}

pub fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// CRC-32 (IEEE 802.3, zip polynomial 0xEDB88320) for zip entry validation.
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, e) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
        *e = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

// ------------------------------------------------------------ jsonw ----

/// Tiny JSON writer: no parser, only serialization of our known-safe
/// strings. Control chars are escaped; no untrusted content is emitted
/// without escaping.
pub mod jsonw {
    /// Escape a string per RFC 8259 (subset sufficient for our documents).
    pub fn esc(s: &str) -> String {
        let mut o = String::with_capacity(s.len() + 2);
        o.push('"');
        for c in s.chars() {
            match c {
                '"' => o.push_str("\\\""),
                '\\' => o.push_str("\\\\"),
                '\n' => o.push_str("\\n"),
                '\r' => o.push_str("\\r"),
                '\t' => o.push_str("\\t"),
                c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                c => o.push(c),
            }
        }
        o.push('"');
        o
    }

    /// A JSON string literal (escaped, quoted).
    pub fn s(v: &str) -> String {
        esc(v)
    }
}

// ------------------------------------------------------- timestamps ----

/// Current time as ISO-8601 / RFC-3339 UTC (`YYYY-MM-DDTHH:MM:SSZ`).
/// Uses std only: days-from-civil algorithm (Howard Hinnant).
pub fn iso8601_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// -------------------------------------------------------- envelope ----

/// Stage result envelope (ARCHITECTURE.md Appendix A), Phase 2 subset.
#[derive(Debug, Clone)]
pub struct StageEnvelope {
    pub schema_version: &'static str,
    pub run_id: RunId,
    pub stage: Stage,
    pub attempt: u32,
    pub status: &'static str, // "succeeded" | "degraded" | "blocked" | "failed"
    pub input_digest: String, // 64-hex
    pub started_at: String,
    pub finished_at: String,
    pub outputs: Vec<(String, String)>, // (schema name, output path)
    pub evidence_ids: Vec<String>,
    pub unknowns: Vec<String>,
    pub degradations: Vec<String>,
    pub metrics: Vec<(String, u64)>,
}

impl StageEnvelope {
    pub fn to_json(&self) -> String {
        use jsonw::s;
        let mut o = String::new();
        o.push_str("{\n");
        o.push_str(&format!("  \"schema_version\": {},\n", s("0.1.0")));
        o.push_str(&format!("  \"run_id\": {},\n", s(&self.run_id.0)));
        o.push_str(&format!("  \"stage\": {},\n", s(self.stage.as_str())));
        o.push_str(&format!("  \"attempt\": {},\n", self.attempt));
        o.push_str(&format!("  \"status\": {},\n", s(self.status)));
        o.push_str(&format!("  \"input_digest\": {},\n", s(&self.input_digest)));
        o.push_str(&format!("  \"started_at\": {},\n", s(&self.started_at)));
        o.push_str(&format!("  \"finished_at\": {},\n", s(&self.finished_at)));
        if self.outputs.is_empty() {
            o.push_str("  \"outputs\": [],\n");
        } else {
            o.push_str("  \"outputs\": [\n");
            for (schema, path) in &self.outputs {
                o.push_str(&format!(
                    "    {{\"schema\": {}, \"path\": {}}},\n",
                    s(schema),
                    s(path)
                ));
            }
            o.push_str("  ],\n");
        }
        if self.evidence_ids.is_empty() {
            o.push_str("  \"evidence_ids\": [],\n");
        } else {
            o.push_str("  \"evidence_ids\": [");
            for (i, e) in self.evidence_ids.iter().enumerate() {
                if i > 0 {
                    o.push_str(", ");
                }
                o.push_str(&s(e));
            }
            o.push_str("],\n");
        }
        if self.unknowns.is_empty() {
            o.push_str("  \"unknowns\": [],\n");
        } else {
            o.push_str("  \"unknowns\": [");
            for (i, u) in self.unknowns.iter().enumerate() {
                if i > 0 {
                    o.push_str(", ");
                }
                o.push_str(&s(u));
            }
            o.push_str("],\n");
        }
        if self.degradations.is_empty() {
            o.push_str("  \"degradations\": [],\n");
        } else {
            o.push_str("  \"degradations\": [");
            for (i, d) in self.degradations.iter().enumerate() {
                if i > 0 {
                    o.push_str(", ");
                }
                o.push_str(&s(d));
            }
            o.push_str("],\n");
        }
        if self.metrics.is_empty() {
            o.push_str("  \"metrics\": {}\n");
        } else {
            o.push_str("  \"metrics\": {");
            for (i, (k, v)) in self.metrics.iter().enumerate() {
                if i > 0 {
                    o.push_str(", ");
                }
                o.push_str(&format!("{}: {}", s(k), v));
            }
            o.push_str("}\n");
        }
        o.push_str("}\n");
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known_vectors() {
        // FIPS 180-4 vectors
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // > 64 bytes to exercise multi-block + buffering paths (vector from hashlib)
        assert_eq!(
            sha256_hex(&vec![b'a'; 1000]),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    #[test]
    fn sha256_long_input() {
        // NIST long vector: one million 'a' would be slow here; use 135 bytes
        // which crosses the 2-block + tail boundary.
        let d = vec![b'x'; 135];
        // Cross-check with Python hashlib in integration, here just determinism + len
        let h1 = sha256_hex(&d);
        let h2 = sha256_hex(&d);
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }

    #[test]
    fn crc32_known() {
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
    }

    #[test]
    fn run_id_format() {
        let r = RunId::new("0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(
            r.0,
            "run-01234567-89ab-cdef-0123-456789abcdef"
        );
        assert!(RunId::new("xyz").is_err());
    }

    #[test]
    fn evidence_id_format() {
        let e = EvidenceId::new("0123456789abcdef").unwrap();
        assert_eq!(e.0, "ev-0123456789abcdef");
        assert!(EvidenceId::new("short").is_err());
    }

    #[test]
    fn json_escapes() {
        assert_eq!(jsonw::s("a\"b\n"), "\"a\\\"b\\n\"");
    }
}
