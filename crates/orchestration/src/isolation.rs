//! P8-01: per-run workspace isolation.
//!
//! Every concurrent run gets its own workspace root:
//! `<base>/<run_id>/{apk-copy, intake, spec, generated, evidence}`
//! The run id is derived from the APK's sha256 (same rule as the rest
//! of the pipeline), so two runs of the same APK converge on the same
//! directory — which is *correct* (they are the same input) — while two
//! DIFFERENT APKs never share a directory.
//!
//! Shared mutable state (the orchestration journal) lives OUTSIDE the
//! run workspaces, guarded by `journal::RunLock`.

use std::path::{Path, PathBuf};

pub const WORKSPACE_ROOT_DEFAULT: &str = "arf-runs";

/// Layout description of one isolated run workspace.
#[derive(Debug, Clone)]
pub struct RunIsolation {
    pub run_id: String,
    pub root: PathBuf,
}

impl RunIsolation {
    /// Derive the isolated workspace for a run id under a base dir.
    /// The directory is created if missing; existing content is kept
    /// (re-runs are idempotent, evidence appends rather than wipes).
    pub fn for_run_id(base: &Path, run_id: &str) -> Result<Self, String> {
        let root = run_dir_for(base, run_id);
        std::fs::create_dir_all(&root).map_err(|e| format!("workspace create: {e}"))?;
        for sub in ["intake", "spec", "generated", "evidence"] {
            let d = root.join(sub);
            std::fs::create_dir_all(&d).map_err(|e| format!("workspace subdir: {e}"))?;
        }
        Ok(Self {
            run_id: run_id.to_string(),
            root,
        })
    }

    pub fn apk_copy(&self, apk: &Path) -> Result<PathBuf, String> {
        // copy inputs into the isolated workspace so concurrent runs
        // never race on the fixture path
        let dest = self.root.join("input.apk");
        if !dest.exists() {
            std::fs::copy(apk, &dest).map_err(|e| format!("apk copy: {e}"))?;
        }
        Ok(dest)
    }
}

/// `<base>/<run_id>` — the canonical run directory rule.
pub fn run_dir_for(base: &Path, run_id: &str) -> PathBuf {
    base.join(run_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn different_run_ids_never_share_directories() {
        let base = std::env::temp_dir().join("arf_p8_iso");
        let _ = std::fs::remove_dir_all(&base);
        let a = RunIsolation::for_run_id(&base, "run-aaaa").unwrap();
        let b = RunIsolation::for_run_id(&base, "run-bbbb").unwrap();
        assert_ne!(a.root, b.root);
        assert!(a.root.ends_with("run-aaaa"));
        assert!(b.root.ends_with("run-bbbb"));
        // subdirs exist for both
        for iso in [&a, &b] {
            for sub in ["intake", "spec", "generated", "evidence"] {
                assert!(iso.root.join(sub).is_dir(), "{} missing {sub}", iso.root.display());
            }
        }
    }

    #[test]
    fn same_run_id_reuses_workspace_and_keeps_content() {
        let base = std::env::temp_dir().join("arf_p8_iso2");
        let _ = std::fs::remove_dir_all(&base);
        let a = RunIsolation::for_run_id(&base, "run-x").unwrap();
        std::fs::write(a.root.join("evidence").join("marker"), b"keep").unwrap();
        let b = RunIsolation::for_run_id(&base, "run-x").unwrap();
        assert_eq!(a.root, b.root);
        assert!(b.root.join("evidence").join("marker").exists(), "re-run wiped content");
    }

    #[test]
    fn apk_copy_is_idempotent_and_isolated() {
        let base = std::env::temp_dir().join("arf_p8_iso3");
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("src.apk");
        std::fs::create_dir_all(&src.parent().unwrap()).unwrap();
        std::fs::write(&src, b"fake-apk").unwrap();
        let iso = RunIsolation::for_run_id(&base, "run-c").unwrap();
        let p1 = iso.apk_copy(&src).unwrap();
        let p2 = iso.apk_copy(&src).unwrap();
        assert_eq!(p1, p2);
        assert!(p1.ends_with("input.apk"));
        assert_eq!(std::fs::read(&p1).unwrap(), b"fake-apk");
    }
}
