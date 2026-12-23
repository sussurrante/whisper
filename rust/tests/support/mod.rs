//! Shared helpers for the model tests: scratch cache roots and real model files from the tooling's
//! dev cache (`cargo xtask core fetch`).
#![allow(dead_code)]
pub mod server;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub fn registry_json() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../spec/registry.json");
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// `(size, sha256)` of a registry entry, read from the specification's file.
pub fn entry(id: &str) -> (u64, String) {
    let registry = registry_json();
    let m = registry["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap();
    (
        m["size"].as_u64().unwrap(),
        m["sha256"].as_str().unwrap().to_string(),
    )
}

/// A fresh, empty directory under the build's scratch space, named for the test.
pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("models-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// `<root>/models/<id>/<sha256>.bin`, with the given content.
pub fn put(root: &Path, id: &str, file: &str, content: &[u8]) -> PathBuf {
    let dir = root.join("models").join(id);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    fs::write(&path, content).unwrap();
    path
}

/// A file of `size` bytes that is all zeros, without writing them.
pub fn sparse(root: &Path, id: &str, file: &str, size: u64) -> PathBuf {
    let dir = root.join("models").join(id);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    fs::File::create(&path).unwrap().set_len(size).unwrap();
    path
}

/// The tooling's flat dev cache (not a model cache).
pub fn dev_cache() -> PathBuf {
    match std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => PathBuf::from(c),
        None => PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/sussurrante-whisper"),
    }
}

/// The real silero file from the dev cache, as the registry's file.
pub fn real_silero() -> Vec<u8> {
    fs::read(dev_cache().join("models/ggml-silero-v6.2.0.bin"))
        .expect("the silero model: run `cargo xtask core fetch`")
}
