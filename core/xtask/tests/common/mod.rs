//! Helpers for the release tests: synthetic goldens trees, and the xtask binary.
#![allow(dead_code)]
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

pub fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .unwrap()
}

pub fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
pub fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

pub fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One goldens directory `<root>/<version>/<target>/` with a valid manifest.
pub fn goldens(root: &Path, version: &str, target: &str, released: bool, goldens: &[(&str, &str)]) {
    goldens_with_engine(root, version, target, released, goldens, &"a".repeat(40));
}

pub fn goldens_with_engine(
    root: &Path,
    version: &str,
    target: &str,
    released: bool,
    goldens: &[(&str, &str)],
    engine: &str,
) {
    let dir = root.join(version).join(target);
    fs::create_dir_all(&dir).unwrap();
    let mut hashes = serde_json::Map::new();
    for (case, body) in goldens {
        fs::write(dir.join(format!("{case}.json")), body).unwrap();
        hashes.insert((*case).into(), sha(body.as_bytes()).into());
    }
    let manifest = serde_json::json!({
        "core_version": version,
        "engine_commit": engine,
        "target": target,
        "released": released,
        "models": {"base": "1".repeat(64)},
        "fixtures": {"jfk.wav": "2".repeat(64)},
        "goldens": hashes,
    });
    fs::write(
        dir.join("MANIFEST.json"),
        serde_json::to_string_pretty(&manifest).unwrap() + "\n",
    )
    .unwrap();
}
