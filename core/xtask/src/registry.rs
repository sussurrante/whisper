//! `cargo xtask registry`: keep every copy of `registry.json` identical to the
//! source of truth in `spec/`.
//!
//! A copy is any file named `registry.json` outside `spec/`, found by walking
//! the repo (skipping `spec/`, build, dependency and VCS directories; a
//! symlinked `registry.json` is compared by content, symlinked directories are
//! not followed), so a package that
//! embeds the registry later is covered without registering it anywhere.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Copies every package embeds, relative to the repo root. `sync` creates a missing one and
/// `check` fails on it, so a package can't ship without its registry. A language package adds
/// its path here (the Rust crate's is `rust/resources/registry.json`, the Go module's `go/resources/registry.json`). Copies found elsewhere by the walk
/// are still checked.
const EMBEDS: &[&str] = &[
    "php/resources/registry.json",
    "rust/resources/registry.json",
    "go/resources/registry.json",
];

const SKIP_DIRS: &[&str] = &[".git", "target", "vendor", "node_modules"];

fn source(root: &Path) -> PathBuf {
    root.join("spec").join("registry.json")
}

fn copies(root: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name();
            if entry.file_type()?.is_dir() {
                let in_spec = path == root.join("spec");
                if !in_spec && !SKIP_DIRS.iter().any(|d| name == *d) {
                    walk(&path, root, out)?;
                }
            } else if name == "registry.json" && path != source(root) {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    for embed in EMBEDS {
        let path = root.join(embed);
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

fn read_source(root: &Path) -> Result<Vec<u8>, String> {
    let path = source(root);
    fs::read(&path).map_err(|e| format!("cannot read the source of truth {}: {e}", path.display()))
}

fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// Fails, naming each copy that differs from `spec/registry.json`.
pub fn check(root: &Path) -> Result<(), String> {
    let want = read_source(root)?;
    let found = copies(root).map_err(|e| e.to_string())?;
    let drifted: Vec<String> = found
        .iter()
        .filter(|p| fs::read(p).map(|got| got != want).unwrap_or(true))
        .map(|p| shown(root, p))
        .collect();
    if drifted.is_empty() {
        println!("registry: {} copies match spec/registry.json", found.len());
        Ok(())
    } else {
        Err(format!(
            "these copies differ from spec/registry.json (run `cargo xtask registry sync`):\n  {}",
            drifted.join("\n  ")
        ))
    }
}

/// Overwrites each copy, creating the declared embeds that don't exist yet from `spec/registry.json`.
pub fn sync(root: &Path) -> Result<(), String> {
    let want = read_source(root)?;
    for copy in copies(root).map_err(|e| e.to_string())? {
        if let Some(dir) = copy.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        }
        fs::write(&copy, &want).map_err(|e| format!("write {}: {e}", copy.display()))?;
        println!("registry: wrote {}", shown(root, &copy));
    }
    Ok(())
}
