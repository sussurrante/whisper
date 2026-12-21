//! `cache_before` and `cache_after` for model-management and core-install cases (the `present` and `corrupt_present`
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
            // Handled by `prepare_core`, which has the core release to copy from.
            "core",
        ]
        .contains(&k.as_str())
        {
            return Err(format!("unknown cache_before key '{k}'"));
        }
    }
    let needs_model = ["part_bytes", "stale_sha", "present", "corrupt_present"]
        .iter()
        .any(|k| obj.contains_key(*k));
    // A case that only prepares the core has no model; the lookup is for the keys that need one.
    let m = if needs_model {
        model(registry, models_dir, model_id)?
    } else {
        Model {
            sha256: String::new(),
            source: PathBuf::new(),
        }
    };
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

/// The Native core a package under test is pinned to, as the tooling built it for the run: the
/// unpacked files (`dir`) and what the pin says about each (`pinned`, name to SHA-256). It is what
/// `cache_before.core` copies into the case's cache root and what `"pinned"` compares with.
#[derive(Debug, Clone)]
pub struct CoreRelease {
    pub version: String,
    pub target: String,
    /// The cdylib's file name (`libsussurrante_whisper.so` or `.dylib`).
    pub library: String,
    pub dir: PathBuf,
    pub pinned: std::collections::BTreeMap<String, String>,
}

impl CoreRelease {
    /// Pins the library and the CLI found in `dir` (the files a shared archive unpacks to).
    pub fn new(version: &str, target: &str, dir: &Path, library: &str) -> Result<Self, String> {
        let mut pinned = std::collections::BTreeMap::new();
        for name in [library, "sussurrante-whisper"] {
            let bytes = std::fs::read(dir.join(name))
                .map_err(|e| format!("{}: {e}", dir.join(name).display()))?;
            pinned.insert(name.to_string(), super::fake::sha256_hex(&bytes));
        }
        Ok(Self {
            version: version.into(),
            target: target.into(),
            library: library.into(),
            dir: dir.to_path_buf(),
            pinned,
        })
    }

    /// `core/<version>/<target>`, relative to a cache root.
    pub fn install_path(&self) -> PathBuf {
        Path::new("core").join(&self.version).join(&self.target)
    }
}

/// `cache_before.core`: `installed` puts the pinned files where an install leaves them;
/// `tampered_library` does the same with the library's first byte flipped (right size, wrong
/// hash). Files are hard-linked where the filesystem allows (a debug cdylib is 50 MB) and copied
/// otherwise; a tampered file is always a fresh copy, so the source is never altered.
pub fn prepare_core(root: &Path, before: &Value, core: &CoreRelease) -> Result<(), String> {
    let Some(state) = before.get("core").and_then(Value::as_str) else {
        return Ok(());
    };
    if !["installed", "tampered_library"].contains(&state) {
        return Err(format!(
            "unknown cache_before.core '{state}' (installed, tampered_library)"
        ));
    }
    let io = |e: std::io::Error| e.to_string();
    let dest = root.join(core.install_path());
    std::fs::create_dir_all(&dest).map_err(io)?;
    for name in core.pinned.keys() {
        let from = core.dir.join(name);
        let to = dest.join(name);
        if state == "tampered_library" && *name == core.library {
            let mut data = std::fs::read(&from).map_err(io)?;
            if let Some(first) = data.first_mut() {
                *first ^= 0xff;
            }
            std::fs::write(&to, data).map_err(io)?;
        } else if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &to).map_err(io)?;
        }
    }
    use std::os::unix::fs::PermissionsExt;
    let cli = dest.join("sussurrante-whisper");
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).map_err(io)?;
    Ok(())
}

/// Compare the cache with `cache_after`; an empty list means it matches.
pub fn check(root: &Path, after: &Value, sha256: &str) -> Vec<String> {
    check_with(root, after, sha256, None)
}

/// [`check`] with a core release: a path may use `{core_version}`, `{target}` and `{library}`,
/// and a value of `"pinned"` means the file exists with the SHA-256 the pin lists for its name.
pub fn check_with(
    root: &Path,
    after: &Value,
    sha256: &str,
    core: Option<&CoreRelease>,
) -> Vec<String> {
    let Some(obj) = after.as_object() else {
        return vec!["cache_after must be an object".into()];
    };
    let mut problems = Vec::new();
    for (rel, want) in obj {
        let mut rel = rel.replace("{sha256}", sha256);
        if let Some(c) = core {
            rel = rel
                .replace("{core_version}", &c.version)
                .replace("{target}", &c.target)
                .replace("{library}", &c.library);
        }
        if Path::new(&rel).is_absolute() || rel.split('/').any(|s| s == "..") {
            problems.push(format!("{rel}: path leaves the cache root"));
            continue;
        }
        if want.as_str() == Some("pinned") {
            let name = rel.rsplit('/').next().unwrap_or_default();
            let pinned = core.and_then(|c| c.pinned.get(name));
            match (pinned, std::fs::read(root.join(&rel))) {
                (None, _) => problems.push(format!(
                    "{rel}: \"pinned\" needs a core release that pins '{name}'"
                )),
                (Some(_), Err(_)) => {
                    problems.push(format!("{rel}: missing, expected the pinned file"))
                }
                (Some(want_sha), Ok(bytes)) if super::fake::sha256_hex(&bytes) != *want_sha => {
                    problems.push(format!(
                        "{rel}: not the pinned file (its SHA-256 differs from the pin)"
                    ))
                }
                _ => {}
            }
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
