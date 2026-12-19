//! A small fake tree for tests: registry-shaped manifest, tiny deterministic model files and
//! one fake core release. Never real models, never committed (the files are written on demand).

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub struct FakeModel {
    pub id: String,
    pub repo: String,
    pub revision: String,
    pub file: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
}

pub struct FakeCore {
    pub tag: String,
    pub asset: String,
    pub bytes: Vec<u8>,
}

pub struct Fake {
    /// A `registry.json`-shaped manifest over the fake models.
    pub registry: PathBuf,
    pub models_dir: PathBuf,
    pub core_dir: PathBuf,
    /// An empty directory for case files.
    pub cases_dir: PathBuf,
    pub models: Vec<FakeModel>,
    pub core: FakeCore,
}

/// Deterministic pseudo-random bytes (xorshift64*), so a flipped byte always changes the hash.
pub fn bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8
        })
        .collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn write(dir: &Path) -> std::io::Result<Fake> {
    let models_dir = dir.join("models");
    let core_dir = dir.join("core");
    let cases_dir = dir.join("cases");
    for d in [&models_dir, &core_dir, &cases_dir] {
        std::fs::create_dir_all(d)?;
    }
    let specs = [("tiny", 64 * 1024usize, 1u64), ("base", 32 * 1024, 2)];
    let mut models = Vec::new();
    for (id, len, seed) in specs {
        let data = bytes(seed, len);
        let file = format!("ggml-{id}.bin");
        std::fs::write(models_dir.join(&file), &data)?;
        models.push(FakeModel {
            id: id.to_string(),
            repo: "fake/whisper.cpp".to_string(),
            revision: "0123456789abcdef0123456789abcdef01234567".to_string(),
            file,
            sha256: sha256_hex(&data),
            bytes: data,
        });
    }
    let entries: Vec<serde_json::Value> = models
        .iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id, "kind": "transcription", "family": "whisper", "format": "ggml",
                "quantisation": "none", "multilingual": true,
                "source": {"repo": m.repo, "revision": m.revision, "file": m.file},
                "size": m.bytes.len(), "sha256": m.sha256, "licence": "MIT"
            })
        })
        .collect();
    let registry = dir.join("registry.json");
    let doc = serde_json::json!({"schema": 1, "default": "tiny", "models": entries});
    std::fs::write(
        &registry,
        serde_json::to_string_pretty(&doc).unwrap() + "\n",
    )?;
    let core = FakeCore {
        tag: "core-v0.0.0".to_string(),
        asset: "sussurrante-whisper-core-shared-x86_64-unknown-linux-gnu.tar.gz".to_string(),
        bytes: bytes(3, 48 * 1024),
    };
    std::fs::create_dir_all(core_dir.join(&core.tag))?;
    std::fs::write(core_dir.join(&core.tag).join(&core.asset), &core.bytes)?;
    Ok(Fake {
        registry,
        models_dir,
        core_dir,
        cases_dir,
        models,
        core,
    })
}
