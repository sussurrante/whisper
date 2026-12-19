//! Locating the repository root.

use std::path::{Path, PathBuf};

/// The repo root: the nearest ancestor of the current directory holding
/// `spec/registry.json`.
pub fn find_root() -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    cwd.ancestors()
        .find(|d| d.join("spec").join("registry.json").is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| "no spec/registry.json above the current directory; pass --root".into())
}
