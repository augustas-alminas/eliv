//! The native workspace's rules, checked by this crate's tests (`tests/`), the way `web/packages/architecture` guards
//! the web workspace. Shared helpers for those tests live here.

use std::path::{Path, PathBuf};

/// The `native/` directory.
pub fn native_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("native/ exists")
}

/// The repository root.
pub fn repo_root() -> PathBuf {
    native_root()
        .join("..")
        .canonicalize()
        .expect("the repo root exists")
}

/// Every file under `dir` with one of `extensions`, skipping build output and the perf env.
pub fn files(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if name != "target"
                    && !name.starts_with("target-")
                    && name != "env"
                    && !name.starts_with('.')
                {
                    pending.push(path);
                }
            } else if path
                .extension()
                .is_some_and(|ext| extensions.contains(&ext.to_string_lossy().as_ref()))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// A path relative to the repository root, with forward slashes, for messages.
pub fn shown(path: &Path) -> String {
    path.strip_prefix(repo_root())
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}
