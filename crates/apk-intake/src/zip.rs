//! ZIP archive reader for APKs: central-directory-only enumeration with
//! local-header cross-validation, CRC-32 verification, and per-entry read
//! bounded by explicit limits. Std-only; no unsafe.

use crate::inflate;
use arf_core::crc32;
use std::io::{Read, Seek, SeekFrom};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZipError {
    NotAZip,
    BadCentralDirectory,
    BadLocalHeader(String),
    UnsupportedMethod(u16, String),
    ReadError(String),
    EntryTooLarge(String),
    CrcMismatch(String),
    LimitExceeded(String),
    Io(String),
}

impl std::fmt::Display for ZipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ZipError::NotAZip => write!(f, "not a zip archive (no EOCD)"),
            ZipError::BadCentralDirectory => write!(f, "corrupt central directory"),
            ZipError::BadLocalHeader(n) => write!(f, "bad local header for entry: {n}"),
            ZipError::UnsupportedMethod(m, n) => write!(f, "unsupported compression {m} for {n}"),
            ZipError::ReadError(m) => write!(f, "read error: {m}"),
            ZipError::EntryTooLarge(n) => write!(f, "entry too large: {n}"),
            ZipError::CrcMismatch(n) => write!(f, "crc mismatch: {n}"),
            ZipError::LimitExceeded(n) => write!(f, "limit exceeded: {n}"),
            ZipError::Io(m) => write!(f, "io error: {m}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Stored,
    Deflate,
    Other(u16),
}

/// One central-directory entry.
#[derive(Debug, Clone)]
pub struct Entry {
    name: String,
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
}

impl Entry {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn compression(&self) -> Compression {
        match self.method {
            0 => Compression::Stored,
            8 => Compression::Deflate,
            m => Compression::Other(m),
        }
    }
    pub fn crc(&self) -> u32 {
        self.crc
    }
    pub fn compressed_size(&self) -> u64 {
        self.compressed_size
    }
    pub fn uncompressed_size(&self) -> u64 {
        self.uncompressed_size
    }
    pub fn local_header_offset(&self) -> u64 {
        self.local_header_offset
    }
}

/// Open zip (APK) by path; parses EOCD + central directory eagerly.
pub struct ZipFile {
    path: std::path::PathBuf,
    file_size: u64,
    entries: Vec<Entry>,
    cd_offset: u64,
}

const EOCD_SIG: u32 = 0x06054b50;
const CD_ENTRY_SIG: u32 = 0x02014b50;
const LOCAL_SIG: u32 = 0x04034b50;
const MAX_COMMENT: usize = 65_535;

impl ZipFile {
    pub fn open(path: &std::path::Path) -> Result<Self, ZipError> {
        let mut f = std::fs::File::open(path).map_err(|e| ZipError::Io(e.to_string()))?;
        let size = f
            .metadata()
            .map_err(|e| ZipError::Io(e.to_string()))?
            .len();
        if size < 22 {
            return Err(ZipError::NotAZip);
        }
        // Find EOCD scanning backwards (max comment 64KiB).
        let scan_start = size.saturating_sub(22 + MAX_COMMENT as u64);
        let scan_len = (size - scan_start) as usize;
        f.seek(SeekFrom::Start(scan_start))
            .map_err(|e| ZipError::Io(e.to_string()))?;
        let mut tail = vec![0u8; scan_len];
        f.read_exact(&mut tail).map_err(|e| ZipError::Io(e.to_string()))?;
        let mut eocd_pos: Option<usize> = None;
        // EOCD lives in the last 22+comment bytes; iterate inclusive of len-22.
        let last = tail.len().saturating_sub(22);
        for i in (0..=last).rev() {
            if u32::from_le_bytes([tail[i], tail[i + 1], tail[i + 2], tail[i + 3]]) == EOCD_SIG {
                eocd_pos = Some(i);
                break;
            }
        }
        let p = eocd_pos.ok_or(ZipError::NotAZip)?;
        // EOCD layout: sig(4) disk#(2) cd-start-disk(2) entries-on-disk(2)
        // entries-total(2) cd-size(4) cd-offset(4) comment-len(2)
        let disk_no = u16::from_le_bytes([tail[p + 4], tail[p + 5]]);
        let cd_start_disk = u16::from_le_bytes([tail[p + 6], tail[p + 7]]);
        let cd_entries_disk = u16::from_le_bytes([tail[p + 8], tail[p + 9]]) as u64;
        let cd_total = u16::from_le_bytes([tail[p + 10], tail[p + 11]]) as u64;
        let cd_size = u32::from_le_bytes([tail[p + 12], tail[p + 13], tail[p + 14], tail[p + 15]])
            as u64;
        let cd_offset = u32::from_le_bytes([tail[p + 16], tail[p + 17], tail[p + 18], tail[p + 19]])
            as u64;
        if disk_no != 0 || cd_start_disk != 0 {
            return Err(ZipError::NotAZip); // multi-disk archives rejected
        }
        if cd_entries_disk != cd_total {
            return Err(ZipError::BadCentralDirectory);
        }

        // Read central directory.
        if cd_offset + cd_size > size {
            return Err(ZipError::BadCentralDirectory);
        }
        f.seek(SeekFrom::Start(cd_offset))
            .map_err(|e| ZipError::Io(e.to_string()))?;
        let mut cd = vec![0u8; cd_size as usize];
        f.read_exact(&mut cd)
            .map_err(|e| ZipError::Io(e.to_string()))?;

        let mut entries = Vec::new();
        let mut off = 0usize;
        let count = cd_total as usize;
        for _ in 0..count {
            if off + 46 > cd.len() {
                return Err(ZipError::BadCentralDirectory);
            }
            if u32::from_le_bytes([cd[off], cd[off + 1], cd[off + 2], cd[off + 3]]) != CD_ENTRY_SIG
            {
                return Err(ZipError::BadCentralDirectory);
            }
            let method = u16::from_le_bytes([cd[off + 10], cd[off + 11]]);
            let crc = u32::from_le_bytes([
                cd[off + 16],
                cd[off + 17],
                cd[off + 18],
                cd[off + 19],
            ]);
            let comp = u32::from_le_bytes([cd[off + 20], cd[off + 21], cd[off + 22], cd[off + 23]])
                as u64;
            let uncomp =
                u32::from_le_bytes([cd[off + 24], cd[off + 25], cd[off + 26], cd[off + 27]])
                    as u64;
            let name_len = u16::from_le_bytes([cd[off + 28], cd[off + 29]]) as usize;
            let extra_len = u16::from_le_bytes([cd[off + 30], cd[off + 31]]) as usize;
            let comment_len = u16::from_le_bytes([cd[off + 32], cd[off + 33]]) as usize;
            let lh_off = u32::from_le_bytes([cd[off + 42], cd[off + 43], cd[off + 44], cd[off + 45]])
                as u64;
            if off + 46 + name_len > cd.len() {
                return Err(ZipError::BadCentralDirectory);
            }
            let name = String::from_utf8_lossy(&cd[off + 46..off + 46 + name_len]).into_owned();
            entries.push(Entry {
                name,
                method,
                crc,
                compressed_size: comp,
                uncompressed_size: uncomp,
                local_header_offset: lh_off,
            });
            off += 46 + name_len + extra_len + comment_len;
        }
        if entries.len() != count {
            return Err(ZipError::BadCentralDirectory);
        }

        Ok(ZipFile {
            path: path.to_path_buf(),
            file_size: size,
            entries,
            cd_offset,
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn file_size(&self) -> u64 {
        self.file_size
    }

    pub fn cd_offset(&self) -> u64 {
        self.cd_offset
    }

    /// Read one entry fully (bounded by `max_bytes`), verifying:
    /// local header signature, name match, sizes, compression method, CRC-32.
    pub fn read_entry(&self, e: &Entry, max_bytes: usize) -> Result<Vec<u8>, ZipError> {
        // Validate local header before trusting CD data for offsets.
        let mut f = std::fs::File::open(&self.path).map_err(|er| ZipError::Io(er.to_string()))?;
        f.seek(SeekFrom::Start(e.local_header_offset))
            .map_err(|er| ZipError::Io(er.to_string()))?;
        let mut lh = [0u8; 30];
        f.read_exact(&mut lh).map_err(|er| ZipError::Io(er.to_string()))?;
        if u32::from_le_bytes([lh[0], lh[1], lh[2], lh[3]]) != LOCAL_SIG {
            return Err(ZipError::BadLocalHeader(e.name.clone()));
        }
        let l_name_len = u16::from_le_bytes([lh[26], lh[27]]) as usize;
        let l_extra_len = u16::from_le_bytes([lh[28], lh[29]]) as usize;
        let mut lname = vec![0u8; l_name_len];
        f.read_exact(&mut lname).map_err(|er| ZipError::Io(er.to_string()))?;
        if lname != e.name.as_bytes() {
            return Err(ZipError::BadLocalHeader(e.name.clone()));
        }
        let data_off = e.local_header_offset + 30 + l_name_len as u64 + l_extra_len as u64;
        if data_off + e.compressed_size > self.file_size {
            return Err(ZipError::BadLocalHeader(e.name.clone()));
        }

        if e.uncompressed_size > max_bytes as u64 {
            return Err(ZipError::EntryTooLarge(e.name.clone()));
        }

        f.seek(SeekFrom::Start(data_off))
            .map_err(|er| ZipError::Io(er.to_string()))?;
        let mut comp_data = vec![0u8; e.compressed_size as usize];
        f.read_exact(&mut comp_data)
            .map_err(|er| ZipError::Io(er.to_string()))?;

        let data: Vec<u8> = match e.compression() {
            Compression::Stored => comp_data,
            Compression::Deflate => {
                inflate::inflate(&comp_data, max_bytes).map_err(|ie| {
                    ZipError::LimitExceeded(format!("{}: {}", e.name, ie))
                })?
            }
            Compression::Other(m) => {
                return Err(ZipError::UnsupportedMethod(m, e.name.clone()))
            }
        };
        if data.len() as u64 != e.uncompressed_size {
            return Err(ZipError::BadLocalHeader(e.name.clone()));
        }
        let actual = crc32(&data);
        if actual != e.crc {
            return Err(ZipError::CrcMismatch(e.name.clone()));
        }
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal stored-method zip in-memory for parser tests.
    fn build_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        let mut offs = Vec::new();
        for (name, data) in files {
            let crc = crc32(data);
            offs.push(out.len() as u32);
            out.extend_from_slice(&LOCAL_SIG.to_le_bytes());
            out.extend_from_slice(&[0, 0]); // version
            out.extend_from_slice(&[0, 0]); // flags
            out.extend_from_slice(&[0, 0]); // method stored
            out.extend_from_slice(&[0, 0, 0, 0]); // time/date
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
        }
        let cd_start = out.len() as u32;
        for (i, (name, data)) in files.iter().enumerate() {
            let crc = crc32(data);
            cd.extend_from_slice(&CD_ENTRY_SIG.to_le_bytes());
            cd.extend_from_slice(&[0x14, 0, 0x14, 0]); // versions
            cd.extend_from_slice(&[0, 0]); // flags
            cd.extend_from_slice(&[0, 0]); // method
            cd.extend_from_slice(&[0, 0, 0, 0]); // time/date
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes()); // extra
            cd.extend_from_slice(&0u16.to_le_bytes()); // comment
            cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
            cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            cd.extend_from_slice(&[0, 0, 0, 0]); // external attrs
            cd.extend_from_slice(&offs[i].to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(&EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&[0, 0]); // disk
        out.extend_from_slice(&[0, 0]); // cd disk
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_start.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out
    }

    #[test]
    fn parse_and_read_stored() {
        let z = build_zip(&[("a.txt", b"hello"), ("AndroidManifest.xml", b"<xml/>")]);
        let tmp = std::env::temp_dir().join("arf_zip_test1.zip");
        std::fs::write(&tmp, &z).unwrap();
        let zip = ZipFile::open(&tmp).unwrap();
        assert_eq!(zip.entries().len(), 2);
        let e = zip.entries().iter().find(|e| e.name() == "a.txt").unwrap();
        let d = zip.read_entry(e, 1024).unwrap();
        assert_eq!(d, b"hello");
        std::fs::remove_file(&tmp).ok();
    }

    #[test]
    fn crc_mismatch_detected() {
        let mut z = build_zip(&[("b.txt", b"world")]);
        // corrupt the data area: find "world" and flip a byte
        let pos = z.windows(5).position(|w| w == b"world").unwrap();
        z[pos] = b'x';
        let tmp = std::env::temp_dir().join("arf_zip_test2.zip");
        std::fs::write(&tmp, &z).unwrap();
        let zip = ZipFile::open(&tmp).unwrap();
        let e = zip.entries().iter().find(|e| e.name() == "b.txt").unwrap();
        let r = zip.read_entry(e, 1024);
        assert!(matches!(r, Err(ZipError::CrcMismatch(_))));
        std::fs::remove_file(&tmp).ok();
    }

    #[test]
    fn not_a_zip() {
        let tmp = std::env::temp_dir().join("arf_zip_test3.zip");
        std::fs::write(&tmp, b"not a zip at all").unwrap();
        assert!(matches!(ZipFile::open(&tmp), Err(ZipError::NotAZip)));
        std::fs::remove_file(&tmp).ok();
    }
}
