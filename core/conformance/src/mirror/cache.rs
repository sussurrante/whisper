//! `cache_before` and `cache_after` for model-management cases (the `present` and `corrupt_present`
//! keys are #43's). Layout follows ADR 0003 and
//! #43: `<root>/models/<id>/<sha256>.bin`, staged as `<sha256>.bin.part` next to it. In a
//! `cache_after` path `{sha256}` stands for the case model's registry hash, so a case survives a
//! registry regeneration.

use serde_json::Value;
use std::path::{Path, PathBuf};

struct Model {
    sha256: String,
    source: PathBuf,
}

fn model(registry: &Path, models_dir: &Path, id: &str) -> Result<Model, String> {
    let text =
        std::fs::read_to_string(registry).map_err(|e| format!("{}: {e}", registry.display()))?;
    let reg: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let m = reg["models"]
        .as_array()
        .and_then(|ms| ms.iter().find(|m| m["id"] == id))
        .ok_or_else(|| format!("the registry has no model '{id}'"))?;
    Ok(Model {
        sha256: m["sha256"]
            .as_str()
            .ok_or("registry entry without sha256")?
            .to_string(),
        source: models_dir.join(
            m["source"]["file"]
                .as_str()
                .ok_or("registry entry without file")?,
        ),
    })
}

/// The registry SHA-256 of a model, for expanding `{sha256}`.
pub fn sha256_of(registry: &Path, id: &str) -> Result<String, String> {
    Ok(model(registry, Path::new(""), id)?.sha256)
}

/// Make `root` look as `before` says. `part_bytes` writes the first N bytes of the real file,
/// so a resumed download ends with the right hash.
pub fn prepare(
    root: &Path,
    before: &Value,
    registry: &Path,
    models_dir: &Path,
    model_id: &str,
) -> Result<(), String> {
    let obj = before.as_object().ok_or("cache_before must be an object")?;
    for k in obj.keys() {
        if ![
            "part_bytes",
            "stale_sha",
            "root_is_file",
            "present",
            "corrupt_present",
        ]
        .contains(&k.as_str())
        {
            return Err(format!("unknown cache_before key '{k}'"));
        }
    }
    let m = model(registry, models_dir, model_id)?;
    let io = |e: std::io::Error| e.to_string();
    let dir = root.join("models").join(model_id);
    if let Some(n) = obj.get("part_bytes").and_then(Value::as_u64) {
        let data = std::fs::read(&m.source).map_err(|e| format!("{}: {e}", m.source.display()))?;
        let n = n as usize;
        if n > data.len() {
            return Err(format!(
                "part_bytes {n} exceeds the file's {} bytes",
                data.len()
            ));
        }
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(dir.join(format!("{}.bin.part", m.sha256)), &data[..n]).map_err(io)?;
    }
    // `present`: the complete real file under its final name. `corrupt_present`: the same size,
    // its first byte flipped (a file only a full re-hash notices).
    let present = obj.get("present").and_then(Value::as_bool) == Some(true);
    let corrupt = obj.get("corrupt_present").and_then(Value::as_bool) == Some(true);
    if present || corrupt {
        let mut data =
            std::fs::read(&m.source).map_err(|e| format!("{}: {e}", m.source.display()))?;
        if corrupt && !data.is_empty() {
            data[0] ^= 0xff;
        }
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(dir.join(format!("{}.bin", m.sha256)), data).map_err(io)?;
    }
    if obj.get("stale_sha").and_then(Value::as_bool) == Some(true) {
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(dir.join(format!("{}.bin", "0".repeat(64))), b"stale").map_err(io)?;
    }
    if obj.get("root_is_file").and_then(Value::as_bool) == Some(true) {
        if root.is_dir() {
            std::fs::remove_dir_all(root).map_err(io)?;
        }
        if let Some(parent) = root.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(root, b"not a directory").map_err(io)?;
    }
    Ok(())
}

/// Compare the cache with `cache_after`; an empty list means it matches.
pub fn check(root: &Path, after: &Value, sha256: &str) -> Vec<String> {
    let Some(obj) = after.as_object() else {
        return vec!["cache_after must be an object".into()];
    };
    let mut problems = Vec::new();
    for (rel, want) in obj {
        let rel = rel.replace("{sha256}", sha256);
        if Path::new(&rel).is_absolute() || rel.split('/').any(|s| s == "..") {
            problems.push(format!("{rel}: path leaves the cache root"));
            continue;
        }
        let meta = std::fs::metadata(root.join(&rel))
            .ok()
            .filter(|m| m.is_file());
        match (want.as_u64(), meta) {
            (None, None) => {}
            (None, Some(_)) => problems.push(format!("{rel}: should be absent")),
            (Some(n), None) => problems.push(format!("{rel}: missing, expected {n} bytes")),
            (Some(n), Some(m)) if m.len() != n => {
                problems.push(format!("{rel}: {} bytes, expected {n}", m.len()))
            }
            _ => {}
        }
    }
    problems
}
