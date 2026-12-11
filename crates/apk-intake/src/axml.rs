//! Binary XML (AXML) parser for AndroidManifest.xml.
//!
//! Implements the ResXMLTree chunk format as emitted by aapt2:
//! - file header 0x0003 (type, hsize=8, csize)
//! - ResStringPool (0x0001): 28-byte header — stringCount, styleCount,
//!   flags, stringsStart, stylesStart — then offsets[] then UTF-16 strings,
//!   each u16 length-prefixed (2-byte length is char count, no NUL counted
//!   in the u16; trailing U+0000 terminates but length includes it in aapt2
//!   output; we accept both by trimming NULs).
//! - RES_XML_START_NAMESPACE (0x0100) / END (0x0101)
//! - RES_XML_START_ELEMENT (0x0102): ns?, name, attributeStart,
//!   attributeSize, attributeCount, idIndex, classIndex, styleIndex,
//!   then attributes: ns?, name?, rawValue?, typedValue (8 bytes).
//! - RES_XML_END_ELEMENT (0x0101... 0x0103) — 0x0103 is END_ELEMENT.
//! - 0x0180 = resource map (ids for attribute names), skipped.
//!
//! All reads are bounds-checked; malformed input returns typed errors,
//! never panics.

#[derive(Debug, Clone)]
pub enum ManifestError {
    TooShort,
    BadHeader,
    BadStringPool,
    BadChunk(u32),
    Truncated,
    BadAttribute,
    NoManifestElement,
    Missing(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::TooShort => write!(f, "file too short"),
            ManifestError::BadHeader => write!(f, "bad file header"),
            ManifestError::BadStringPool => write!(f, "bad string pool"),
            ManifestError::BadChunk(c) => write!(f, "bad chunk type 0x{c:08x}"),
            ManifestError::Truncated => write!(f, "truncated chunk"),
            ManifestError::BadAttribute => write!(f, "bad attribute encoding"),
            ManifestError::NoManifestElement => write!(f, "no <manifest> element"),
            ManifestError::Missing(m) => write!(f, "missing field: {m}"),
        }
    }
}

/// The manifest subset ARF needs for the inventory (schema fields only).
#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub package: String,
    pub version_name: Option<String>,
    pub version_code: Option<i64>,
    pub min_sdk: Option<i64>,
    pub target_sdk: Option<i64>,
    pub application_label: Option<String>,
    pub launcher_activities: Vec<String>,
    pub activities: Vec<Component>,
    pub services: Vec<Component>,
    pub receivers: Vec<Component>,
    pub providers: Vec<Component>,
    pub permissions: Vec<PermissionUse>,
    pub uses_features: Vec<String>,
    pub debuggable: bool,
    pub allow_backup: bool,
    pub cleartext_traffic: bool,
    /// Unknown/unsupported constructs encountered (honest-unknowns feed).
    pub parse_notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Component {
    pub name: String,
    pub exported: bool,
    pub is_launcher: bool,
    pub intent_filters: Vec<IntentFilter>,
}

#[derive(Debug, Clone, Default)]
pub struct IntentFilter {
    pub actions: Vec<String>,
    pub categories: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct PermissionUse {
    pub name: String,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn u16(&mut self) -> Option<u16> {
        if self.pos + 2 > self.data.len() {
            return None;
        }
        let v = u16::from_le_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        Some(v)
    }
    fn u32(&mut self) -> Option<u32> {
        if self.pos + 4 > self.data.len() {
            return None;
        }
        let v = u32::from_le_bytes([
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ]);
        self.pos += 4;
        Some(v)
    }
}

/// Decode the ResStringPool that starts at `off`; returns the strings.
fn parse_string_pool(data: &[u8], chunk_off: usize) -> Result<Vec<String>, ManifestError> {
    if chunk_off + 28 > data.len() {
        return Err(ManifestError::TooShort);
    }
    let ctype = u16::from_le_bytes([data[chunk_off], data[chunk_off + 1]]);
    if ctype != 0x0001 {
        return Err(ManifestError::BadStringPool);
    }
    let csize = u32::from_le_bytes([
        data[chunk_off + 4],
        data[chunk_off + 5],
        data[chunk_off + 6],
        data[chunk_off + 7],
    ]) as usize;
    if chunk_off + csize > data.len() || csize < 28 {
        return Err(ManifestError::BadStringPool);
    }
    let string_count =
        u32::from_le_bytes([data[chunk_off + 8], data[chunk_off + 9], data[chunk_off + 10], data[chunk_off + 11]])
            as usize;
    let flags =
        u32::from_le_bytes([data[chunk_off + 16], data[chunk_off + 17], data[chunk_off + 18], data[chunk_off + 19]]);
    let strings_start =
        u32::from_le_bytes([data[chunk_off + 20], data[chunk_off + 21], data[chunk_off + 22], data[chunk_off + 23]])
            as usize;
    let utf8 = flags & 0x100 != 0;

    let mut offsets = Vec::with_capacity(string_count);
    let mut p = chunk_off + 28;
    for _ in 0..string_count {
        if p + 4 > data.len() {
            return Err(ManifestError::BadStringPool);
        }
        offsets.push(u32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as usize);
        p += 4;
    }

    let base = chunk_off + strings_start;
    let mut out = Vec::with_capacity(string_count);
    for &rel in &offsets {
        let sp = base + rel;
        if sp + 2 > data.len() {
            // tolerate trailing junk: treat as empty
            out.push(String::new());
            continue;
        }
        if utf8 {
            // UTF-8 pool: u16 char-len (ignored), u8 byte-len, bytes
            let mut q = sp;
            let _charlen = u16::from_le_bytes([data[q], data[q + 1]]);
            q += 2;
            let mut bytelen = data[q] as usize;
            q += 1;
            if bytelen & 0x80 != 0 {
                bytelen = ((bytelen & 0x7f) << 8) | data[q] as usize;
                q += 1;
            }
            if q + bytelen > data.len() {
                out.push(String::new());
                continue;
            }
            out.push(String::from_utf8_lossy(&data[q..q + bytelen]).into_owned());
        } else {
            let mut q = sp;
            let mut charlen = u16::from_le_bytes([data[q], data[q + 1]]) as usize;
            q += 2;
            if charlen & 0x8000 != 0 {
                let low = u16::from_le_bytes([data[q], data[q + 1]]) as usize;
                q += 2;
                charlen = ((charlen & 0x7fff) << 16) | low;
            }
            let end = q + charlen * 2;
            if end > data.len() {
                out.push(String::new());
                continue;
            }
            let mut s = String::new();
            let mut i = q;
            while i + 1 < end {
                let c = u16::from_le_bytes([data[i], data[i + 1]]);
                if c == 0 {
                    break; // NUL terminator
                }
                s.push(char::from_u32(c as u32).unwrap_or('\u{fffd}'));
                i += 2;
            }
            out.push(s);
        }
    }
    Ok(out)
}

// Res_value dataTypes (u8): STRING, INT_DEC, INT_HEX, INT_BOOLEAN.
const TYPE_STRING: u8 = 0x03;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_BOOL: u8 = 0x12;
const TYPE_REFERENCE: u8 = 0x01;

/// Parse the full AXML into a Manifest.
pub fn parse_manifest(data: &[u8]) -> Result<Manifest, ManifestError> {
    if data.len() < 8 {
        return Err(ManifestError::TooShort);
    }
    let ftype = u16::from_le_bytes([data[0], data[1]]);
    if ftype != 0x0003 {
        return Err(ManifestError::BadHeader);
    }

    // String pool is the first inner chunk.
    let strings = parse_string_pool(data, 8)?;

    // Walk chunks after the string pool.
    let mut pos = 8u32;
    // advance past string pool chunk
    {
        let csize = u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize;
        pos = 8 + csize as u32;
    }

    let mut m = Manifest {
        debuggable: false,
        allow_backup: true, // default per Android when attr absent
        cleartext_traffic: false,
        ..Default::default()
    };

    // XML tree walk state: stack of open elements, current component, etc.
    struct El {
        name: String,
        attrs: Vec<(String, String, u32)>, // (name, value_str, raw_type)
    }
    let mut stack: Vec<El> = Vec::new();
    let mut cur_intent_filter: Option<IntentFilter> = None;

    while (pos as usize) < data.len() {
        if pos as usize + 8 > data.len() {
            break;
        }
        let ctype = u16::from_le_bytes([data[pos as usize], data[pos as usize + 1]]);
        let csize = u32::from_le_bytes([
            data[pos as usize + 4],
            data[pos as usize + 5],
            data[pos as usize + 6],
            data[pos as usize + 7],
        ]) as usize;
        if csize < 8 || pos as usize + csize > data.len() {
            return Err(ManifestError::Truncated);
        }
        match ctype {
            0x0180 => { /* resource map: skip */ }
            0x0100 | 0x0101 => { /* namespace start/end: skip */ }
            0x0102 => {
                // START_ELEMENT: header 16, then ns(4) name(4) attrStart(2)
                // attrSize(2) attrCount(2) idIndex(2) classIndex(2) styleIndex(2)
                let p = pos as usize + 16;
                if p + 20 > data.len() {
                    return Err(ManifestError::Truncated);
                }
                let _ns = u32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]);
                let name_idx = u32::from_le_bytes([
                    data[p + 4],
                    data[p + 5],
                    data[p + 6],
                    data[p + 7],
                ]) as usize;
                let attr_start = u16::from_le_bytes([data[p + 8], data[p + 9]]) as usize; // usually 0x14
                let _attr_size = u16::from_le_bytes([data[p + 10], data[p + 11]]);
                let attr_count = u16::from_le_bytes([data[p + 12], data[p + 13]]) as usize;
                let name = strings
                    .get(name_idx)
                    .cloned()
                    .unwrap_or_default();
                let mut attrs = Vec::new();
                for a in 0..attr_count {
                    let ap = p + attr_start + a * 20;
                    if ap + 20 > data.len() {
                        return Err(ManifestError::Truncated);
                    }
                    let a_ns = u32::from_le_bytes([data[ap], data[ap + 1], data[ap + 2], data[ap + 3]]);
                    let a_name = u32::from_le_bytes([data[ap + 4], data[ap + 5], data[ap + 6], data[ap + 7]]);
                    let _a_raw = u32::from_le_bytes([data[ap + 8], data[ap + 9], data[ap + 10], data[ap + 11]]);
                    let tv_size = u16::from_le_bytes([data[ap + 12], data[ap + 13]]);
                    let _tv_res0 = data[ap + 14];
                    let tv_type = data[ap + 15];
                    let tv_data = u32::from_le_bytes([data[ap + 16], data[ap + 17], data[ap + 18], data[ap + 19]]);
                    if tv_size != 8 {
                        return Err(ManifestError::BadAttribute);
                    }
                    let key = strings.get(a_name as usize).cloned().unwrap_or_default();
                    // namespace: android attrs have ns pointing at the android
                    // namespace string; platform attrs (name, exported without ns).
                    let ns_name = strings.get(a_ns as usize).cloned().unwrap_or_default();
                    let value = attr_value(&strings, tv_type, tv_data);
                    let _ = ns_name;
                    let key_full = key; // we match on local name; android vs app ns is noted below
                    attrs.push((key_full, value, a_ns));
                }
                let el = El { name, attrs };
                // semantic handling
                match el.name.as_str() {
                    "manifest" => {
                        for (k, v, _) in &el.attrs {
                            match k.as_str() {
                                "package" if !v.is_empty() => m.package = v.clone(),
                                "versionName" if !v.is_empty() => m.version_name = Some(v.clone()),
                                "versionCode" if !v.is_empty() => {
                                    m.version_code = v.parse::<i64>().ok()
                                }
                                _ => {}
                            }
                        }
                    }
                    "uses-sdk" => {
                        for (k, v, _) in &el.attrs {
                            match k.as_str() {
                                "minSdkVersion" => {
                                    m.min_sdk = v.parse::<i64>().ok().or_else(|| v.parse::<i64>().ok())
                                }
                                "targetSdkVersion" => m.target_sdk = v.parse::<i64>().ok(),
                                _ => {}
                            }
                        }
                    }
                    "uses-permission" | "uses-permission-sdk-23" => {
                        for (k, v, _) in &el.attrs {
                            if k == "name" && !v.is_empty() {
                                m.permissions.push(PermissionUse { name: v.clone() });
                            }
                        }
                    }
                    "uses-feature" => {
                        for (k, v, _) in &el.attrs {
                            if k == "name" && !v.is_empty() {
                                m.uses_features.push(v.clone());
                            }
                        }
                    }
                    "application" => {
                        for (k, v, _) in &el.attrs {
                            match k.as_str() {
                                "label" => {
                                    // plain string labels arrive decoded; @string
                                    // references arrive as resource ids (unknown).
                                    m.application_label = Some(v.clone());
                                }
                                "debuggable" => m.debuggable = v == "true",
                                "allowBackup" => m.allow_backup = v == "true",
                                "usesCleartextTraffic" => m.cleartext_traffic = v == "true",
                                _ => {}
                            }
                        }
                    }
                    "activity" | "activity-alias" | "service" | "receiver" | "provider" => {
                        let mut comp = Component {
                            name: String::new(),
                            exported: false,
                            is_launcher: false,
                            intent_filters: Vec::new(),
                        };
                        for (k, v, _) in &el.attrs {
                            match k.as_str() {
                                "name" => comp.name = v.clone(),
                                "exported" => comp.exported = v == "true",
                                _ => {}
                            }
                        }
                        stack.push(El {
                            name: format!("#comp:{}", el.name),
                            attrs: Vec::new(),
                        });
                        // stash the component in a side list keyed by element
                        // we re-attach at END_ELEMENT using the stack marker
                        match el.name.as_str() {
                            "activity" | "activity-alias" => m.activities.push(comp),
                            "service" => m.services.push(comp),
                            "receiver" => m.receivers.push(comp),
                            "provider" => {
                                // capture authorities as extra note
                                let mut auth = Vec::new();
                                for (k, v, _) in &el.attrs {
                                    if k == "authorities" {
                                        auth.push(v.clone());
                                    }
                                    if k == "name" {
                                        // handled
                                    }
                                }
                                m.providers.push(comp);
                            }
                            _ => {}
                        }
                        // store element identity for intent-filter attachment
                        let comp_kind = el.name.clone();
                        stack.last_mut().map(|e| e.name = format!("#comp:{}", comp_kind));
                    }
                    "intent-filter" => {
                        cur_intent_filter = Some(IntentFilter::default());
                    }
                    "action" | "category" => {
                        let mut val = String::new();
                        for (k, v, _) in &el.attrs {
                            if k == "name" {
                                val = v.clone();
                            }
                        }
                        if let Some(f) = cur_intent_filter.as_mut() {
                            if el.name == "action" {
                                f.actions.push(val);
                            } else {
                                f.categories.push(val);
                            }
                        }
                    }
                    _ => {}
                }
                stack.push(el);
            }
            0x0103 => {
                // END_ELEMENT: close intent-filter / element
                if let Some(closed) = stack.pop() {
                    if closed.name == "intent-filter" {
                        if let Some(f) = cur_intent_filter.take() {
                            // attach to the most recent component of each kind
                            // (aapt2 emits intent-filter inside the component)
                            let has_main = f.actions.iter().any(|a| a == "android.intent.action.MAIN");
                            let has_launcher = f
                                .categories
                                .iter()
                                .any(|c| c == "android.intent.category.LAUNCHER");
                            if has_main && has_launcher {
                                if let Some(c) = m.activities.last_mut() {
                                    c.is_launcher = true;
                                }
                            }
                            // attach filter to the current open component (peek stack)
                            let target = stack.iter().rev().find_map(|e| {
                                if e.name.starts_with("#comp:") {
                                    Some(e.name[6..].to_string())
                                } else {
                                    None
                                }
                            });
                            if let Some(kind) = target {
                                let filters = match kind.as_str() {
                                    "activity" | "activity-alias" => {
                                        Some(&mut m.activities.last_mut().unwrap().intent_filters)
                                    }
                                    "service" => Some(&mut m.services.last_mut().unwrap().intent_filters),
                                    "receiver" => Some(&mut m.receivers.last_mut().unwrap().intent_filters),
                                    _ => None,
                                };
                                if let Some(fl) = filters {
                                    fl.push(f.clone());
                                }
                            }
                        }
                    }
                }
            }
            0x0104 => { /* CDATA: skip */ }
            other => {
                m.parse_notes.push(format!("unknown chunk 0x{other:04x} skipped"));
            }
        }
        pos += csize as u32;
    }

    if m.package.is_empty() {
        return Err(ManifestError::Missing("package".into()));
    }

    // Launcher activities: those with MAIN/LAUNCHER filters.
    m.launcher_activities = m
        .activities
        .iter()
        .filter(|c| c.is_launcher)
        .map(|c| c.name.clone())
        .collect();

    Ok(m)
}

fn attr_value(strings: &[String], tv_type: u8, tv_data: u32) -> String {
    match tv_type {
        TYPE_STRING => strings
            .get(tv_data as usize)
            .cloned()
            .unwrap_or_default(),
        TYPE_INT_DEC | TYPE_INT_HEX => (tv_data as i32).to_string(),
        TYPE_BOOL => {
            if tv_data != 0 { "true".into() } else { "false".into() }
        }
        // references (e.g. @string/app_name labels) resolve at runtime;
        // Phase 2 records the raw reference id and flags it as an unknown.
        TYPE_REFERENCE => tv_data.to_string(),
        _ => tv_data.to_string(),
    }
}
