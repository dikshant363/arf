//! arf-apk-intake: APK_INTAKE stage implementation.
//!
//! Parses an APK (a ZIP) with defense-in-depth guards, extracts the binary
//! AndroidManifest.xml (AXML), and emits a machine-readable inventory plus
//! evidence records. Pure std implementation — no external dependencies,
//! no untrusted code execution, no panic paths on malformed input.

use arf_core::{ArfError, Result};

pub mod axml;
pub mod inflate;
pub mod zip;

pub use axml::{Manifest, ManifestError};
pub use zip::{Entry, ZipError, ZipFile};

/// Hard limits applied to every intake (SECURITY.md boundary B1).
#[derive(Debug, Clone, Copy)]
pub struct IntakeLimits {
    /// Max entries in the central directory.
    pub max_entries: usize,
    /// Max total *uncompressed* bytes across all entries (bomb guard).
    pub max_total_uncompressed: u64,
    /// Max single-entry uncompressed size.
    pub max_entry_uncompressed: u64,
    /// Max decompressed bytes we will materialize for any single entry scan.
    pub max_scan_bytes: usize,
    /// Max APK file size on disk.
    pub max_file_size: u64,
}

impl Default for IntakeLimits {
    fn default() -> Self {
        IntakeLimits {
            max_entries: 20_000,
            max_total_uncompressed: 4 * 1024 * 1024 * 1024, // 4 GiB
            max_entry_uncompressed: 1 * 1024 * 1024 * 1024, // 1 GiB
            max_scan_bytes: 256 * 1024 * 1024,               // 256 MiB per entry read
            max_file_size: 2 * 1024 * 1024 * 1024,           // 2 GiB
        }
    }
}

/// Reason an intake was rejected (feeds the BLOCKING envelope).
#[derive(Debug, Clone)]
pub enum RejectionReason {
    NotAZip,
    BadCentralDirectory,
    EntryCountExceeded,
    TotalUncompressedExceeded,
    EntryTooLarge,
    FileTooLarge,
    ManifestMissing,
    ManifestUnparseable(String),
    DuplicateEntryName,
    UnsafeEntryName(String),
    CrcMismatch(String),
}

impl std::fmt::Display for RejectionReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RejectionReason::NotAZip => write!(f, "not a zip archive"),
            RejectionReason::BadCentralDirectory => write!(f, "corrupt central directory"),
            RejectionReason::EntryCountExceeded => write!(f, "entry count exceeds limit"),
            RejectionReason::TotalUncompressedExceeded => {
                write!(f, "total uncompressed size exceeds limit (zip bomb guard)")
            }
            RejectionReason::EntryTooLarge => write!(f, "single entry uncompressed size exceeds limit"),
            RejectionReason::FileTooLarge => write!(f, "apk file exceeds size limit"),
            RejectionReason::ManifestMissing => write!(f, "AndroidManifest.xml missing"),
            RejectionReason::ManifestUnparseable(e) => write!(f, "manifest unparseable: {e}"),
            RejectionReason::DuplicateEntryName => write!(f, "duplicate entry name"),
            RejectionReason::UnsafeEntryName(n) => write!(f, "unsafe entry name: {n}"),
            RejectionReason::CrcMismatch(n) => write!(f, "crc mismatch on entry: {n}"),
        }
    }
}

/// Intake summary facts about the archive structure.
#[derive(Debug, Default)]
pub struct ZipFacts {
    pub entry_count: usize,
    pub total_uncompressed: u64,
    pub dex_files: usize,
    pub dex_bytes: u64,
    pub native_libs: Vec<(String, String)>, // (file_name, abi)
    pub asset_count: u64,
    pub asset_bytes: u64,
    pub has_manifest: bool,
    pub compression_kinds: std::collections::BTreeSet<String>,
}

/// Full APK_INTAKE result (before inventory serialization).
#[derive(Debug)]
pub struct IntakeResult {
    pub apk_sha256: String,
    pub apk_size: u64,
    pub manifest: Manifest,
    pub zip_facts: ZipFacts,
    pub manifest_bytes: usize,
    pub warnings: Vec<String>,
    pub unknowns: Vec<String>,
}

/// Read + parse an APK within `limits`. All rejections are typed.
pub fn intake(apk_path: &std::path::Path, limits: &IntakeLimits) -> Result<IntakeResult> {
    let meta = std::fs::metadata(apk_path)
        .map_err(|e| ArfError::Invalid(format!("apk unreadable: {e}")))?;
    if meta.len() == 0 {
        return Err(ArfError::Invalid("apk file is empty".into()));
    }
    if meta.len() > limits.max_file_size {
        return Err(ArfError::Invalid(
            RejectionReason::FileTooLarge.to_string(),
        ));
    }

    // Digest the whole file first (content-addressing root).
    let mut hasher = arf_core::Sha256::new();
    let mut f = std::fs::File::open(apk_path)?;
    let mut buf = vec![0u8; 64 * 1024];
    use std::io::Read;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let apk_sha256 = arf_core::to_hex(&hasher.finish());

    let zip = ZipFile::open(apk_path).map_err(|e| ArfError::Invalid(e.to_string()))?;
    let entries = zip.entries();

    // Guards: entry count, duplicate names, unsafe names, total size.
    let mut names = std::collections::BTreeSet::new();
    let mut total_uncompressed: u64 = 0;
    let mut facts = ZipFacts::default();
    let mut warnings = Vec::new();

    if entries.len() > limits.max_entries {
        return Err(ArfError::Invalid(
            RejectionReason::EntryCountExceeded.to_string(),
        ));
    }

    for e in entries {
        let name = e.name();
        if !names.insert(name.to_string()) {
            return Err(ArfError::Invalid(
                RejectionReason::DuplicateEntryName.to_string(),
            ));
        }
        // Zip-slip guard: entry names must be relative, no parent traversal.
        if name.starts_with('/')
            || name.split('/').any(|seg| seg == "..")
            || name.contains('\\')
            || name.contains('\0')
        {
            return Err(ArfError::Invalid(
                RejectionReason::UnsafeEntryName(name.chars().take(80).collect()).to_string(),
            ));
        }
        let unc = e.uncompressed_size() as u64;
        if unc > limits.max_entry_uncompressed {
            return Err(ArfError::Invalid(RejectionReason::EntryTooLarge.to_string()));
        }
        total_uncompressed += unc;
        if total_uncompressed > limits.max_total_uncompressed {
            return Err(ArfError::Invalid(
                RejectionReason::TotalUncompressedExceeded.to_string(),
            ));
        }

        facts.entry_count += 1;
        facts.total_uncompressed += unc;
        facts
            .compression_kinds
            .insert(if e.compression() == zip::Compression::Stored {
                "stored".into()
            } else {
                "deflate".into()
            });

        if name == "AndroidManifest.xml" {
            facts.has_manifest = true;
        } else if name.starts_with("classes") && name.ends_with(".dex") {
            facts.dex_files += 1;
            facts.dex_bytes += unc;
        } else if let Some(rest) = name.strip_prefix("lib/") {
            // lib/<abi>/<file>.so
            if let Some(abi) = rest.split('/').next() {
                let file = rest.split('/').nth(1).unwrap_or("").to_string();
                if file.ends_with(".so") {
                    facts.native_libs.push((file, abi.to_string()));
                }
            }
        } else if name.starts_with("assets/") {
            facts.asset_count += 1;
            facts.asset_bytes += unc;
        }
    }

    if !facts.has_manifest {
        return Err(ArfError::Invalid(RejectionReason::ManifestMissing.to_string()));
    }

    // Read the manifest entry with a per-entry size guard and CRC check.
    let me = entries
        .iter()
        .find(|e| e.name() == "AndroidManifest.xml")
        .expect("checked above");
    if me.uncompressed_size() as u64 > limits.max_scan_bytes as u64 {
        return Err(ArfError::Invalid(RejectionReason::EntryTooLarge.to_string()));
    }
    let raw = zip
        .read_entry(me, limits.max_scan_bytes)
        .map_err(|e| ArfError::Invalid(format!("manifest read failed: {e}")))?;
    let manifest = axml::parse_manifest(&raw)
        .map_err(|e| ArfError::Invalid(RejectionReason::ManifestUnparseable(e.to_string()).to_string()))?;

    if facts.dex_files == 0 {
        warnings.push("no classes.dex found (resource-only or dynamic-feature APK?)".into());
    }

    let unknowns = vec![
        "certificate fingerprints not yet extracted (apksigner integration lands in Phase 2 follow-up)".to_string(),
        "runtime behavior not observed during intake".to_string(),
    ];

    Ok(IntakeResult {
        apk_sha256,
        apk_size: meta.len(),
        manifest,
        zip_facts: facts,
        manifest_bytes: raw.len(),
        warnings,
        unknowns,
    })
}
