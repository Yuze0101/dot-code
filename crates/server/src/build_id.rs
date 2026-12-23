use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub const SOURCE_CRATES: &[&str] = &["crates/core", "crates/host", "crates/server", "crates/cli"];
pub const MANIFEST_FILES: &[&str] = &[
    "Cargo.toml",
    "crates/core/Cargo.toml",
    "crates/host/Cargo.toml",
    "crates/server/Cargo.toml",
    "crates/cli/Cargo.toml",
    "crates/server/build.rs",
];

fn collect_dir(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("cannot inspect {}: {error}", entry.path().display()))?;
        if file_type.is_dir() {
            collect_dir(&entry.path(), files)?;
        } else if file_type.is_file() {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn collect_files(repo_root: &Path) -> Result<Vec<PathBuf>, String> {
    if !repo_root.is_dir() {
        return Err(format!(
            "repository root {} does not exist",
            repo_root.display()
        ));
    }
    let mut files = Vec::new();
    for crate_dir in SOURCE_CRATES {
        let source_dir = repo_root.join(crate_dir).join("src");
        if !source_dir.is_dir() {
            return Err(format!(
                "source directory {} does not exist",
                source_dir.display()
            ));
        }
        collect_dir(&source_dir, &mut files)?;
    }
    for manifest in MANIFEST_FILES {
        let path = repo_root.join(manifest);
        if path.is_file() {
            files.push(path);
        } else if *manifest != "crates/server/build.rs" {
            return Err(format!("missing {}", path.display()));
        }
    }
    files.sort();
    Ok(files)
}

pub fn source_fingerprint(repo_root: &Path) -> Result<String, String> {
    let files = collect_files(repo_root)?;
    let mut hasher = Sha256::new();
    for path in files {
        let relative = path
            .strip_prefix(repo_root)
            .map_err(|error| error.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let bytes =
            fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn watched_paths(repo_root: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for crate_dir in SOURCE_CRATES {
        let source_dir = repo_root.join(crate_dir).join("src");
        paths.push(source_dir.clone());
        let mut files = Vec::new();
        if collect_dir(&source_dir, &mut files).is_ok() {
            paths.extend(files);
        }
    }
    for manifest in MANIFEST_FILES {
        let path = repo_root.join(manifest);
        if path.exists() {
            paths.push(path);
        }
    }
    paths.sort();
    paths.dedup();
    paths
}
