//! Model management over the Model cache (#25 Q10, ADR 0003): `path`, `list`, `verify`, `prune` and,
//! with the `download` feature, `download`. Custom models (paths) never appear here. Loading a model
//! never downloads: a missing model fails with `model_missing` naming `models().download`.
use crate::cache::{self, Locked};
use crate::error::{Error, ErrorCategory};
use crate::registry::{self, ModelEntry};
use crate::whisper::Config;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a registry model stands in the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModelState {
    /// Verified, under its content-pinned name, with the registry's size.
    Present,
    /// Not in the cache.
    Missing,
    /// A file the registry no longer vouches for (see [`Models::prune`]).
    Stale,
}

impl ModelState {
    /// The state's name on the wire (`present`, `missing`, `stale`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Missing => "missing",
            Self::Stale => "stale",
        }
    }
}

/// One line of [`Models::list`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ModelStatus {
    /// The Model ID (the cache directory's name for a stale entry).
    pub id: String,
    pub state: ModelState,
    /// The file, for a present or stale entry.
    pub path: Option<PathBuf>,
    /// The file's size in bytes, for a present or stale entry.
    pub size: Option<u64>,
}

/// Model management, from [`Whisper::models`](crate::Whisper::models). Cheap to create.
#[derive(Clone, Debug)]
pub struct Models {
    pub(crate) config: Arc<Config>,
}

struct Found {
    id: String,
    kind: Kind,
    path: PathBuf,
    bytes: u64,
    stale: bool,
}

#[derive(PartialEq)]
enum Kind {
    Bin,
    Part,
    Lock,
}

fn is_entry_name(name: &str) -> Option<(&str, Kind)> {
    let (hash, ext) = name.split_once('.')?;
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let kind = match ext {
        "bin" => Kind::Bin,
        "bin.part" => Kind::Part,
        "lock" => Kind::Lock,
        _ => return None,
    };
    Some((hash, kind))
}

fn sorted_dir(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().to_str()?.to_string(), e.path())))
        .collect();
    out.sort();
    out
}

impl Models {
    /// The model cache root in effect: the builder's `cache_root`, else `SUSSURRANTE_WHISPER_CACHE`,
    /// else `$XDG_CACHE_HOME/sussurrante-whisper`, else `~/.cache/sussurrante-whisper`.
    pub fn cache_root(&self) -> Result<PathBuf, Error> {
        cache::resolve_root(self.config.cache_root.as_deref())
    }

    /// The cached file of a registry model, if it is there: a regular file of the registry's size,
    /// which exists under its content-pinned name only once verified. `None` for a model that is
    /// missing, an ID the registry does not list, or a cache root that cannot be worked out.
    pub fn path(&self, id: &str) -> Option<PathBuf> {
        let entry = registry::find(id)?;
        let path = self.pinned_path(id).ok()?;
        present_size(&path, entry).map(|_| path)
    }

    /// Where a registry model's file is, or would be.
    pub(crate) fn pinned_path(&self, id: &str) -> Result<PathBuf, Error> {
        let entry = require(id)?;
        Ok(cache::model_dir(&self.cache_root()?, id).join(format!("{}.bin", entry.sha256)))
    }

    fn existing_root(&self) -> Result<PathBuf, Error> {
        let root = self.cache_root()?;
        if root.exists() && !root.is_dir() {
            return Err(Error::new(
                ErrorCategory::CacheUnusable,
                format!(
                    "the model cache root {} is not a directory: pass another `cache_root` to the builder or set {}",
                    root.display(),
                    cache::ENV
                ),
            ));
        }
        Ok(root)
    }

    /// Every registry model as present or missing, then every stale file: an entry the registry no
    /// longer lists, or a current file of the wrong size. Loose files in `models/` (the tooling's
    /// flat dev cache, say) are not cache entries and are never listed. A `.part` of the current file
    /// is a download in progress, not stale.
    pub fn list(&self) -> Result<Vec<ModelStatus>, Error> {
        let root = self.existing_root()?;
        let mut out = Vec::new();
        for entry in registry::entries() {
            let file = cache::model_dir(&root, &entry.id).join(format!("{}.bin", entry.sha256));
            let size = present_size(&file, entry);
            out.push(match size {
                Some(size) => ModelStatus {
                    id: entry.id.clone(),
                    state: ModelState::Present,
                    path: Some(file),
                    size: Some(size),
                },
                None => ModelStatus {
                    id: entry.id.clone(),
                    state: ModelState::Missing,
                    path: None,
                    size: None,
                },
            });
        }
        for f in entries(&root) {
            if f.stale && f.kind != Kind::Lock {
                out.push(ModelStatus {
                    id: f.id,
                    state: ModelState::Stale,
                    path: Some(f.path),
                    size: Some(f.bytes),
                });
            }
        }
        Ok(out)
    }

    /// Checks a cached model against its SHA-256 (a full re-hash, on demand; loading only checks the
    /// size), under the model's lock, so it waits for a download in progress. A file that fails is
    /// removed: a file at its final name is supposed to have been verified, and a corrupt one would
    /// look verified for ever. The cache is re-downloadable, so removing is safe. An absent model is
    /// `model_missing`; a mismatch is `verification_failed`.
    pub fn verify(&self, id: &str) -> Result<(), Error> {
        let entry = require(id)?;
        let root = self.cache_root()?;
        let lock = cache::lock(&root, id, &entry.sha256, false, true, &mut || {})?;
        let path = self.pinned_path(id)?;
        if matches!(lock, Locked::NoDir) || !cache::is_regular(&path) {
            return Err(Error::new(
                ErrorCategory::ModelMissing,
                format!("model '{id}' is not in the cache: run models().download(\"{id}\")"),
            ));
        }
        let ok = fs::metadata(&path).map(|m| m.len()).ok() == Some(entry.size)
            && sha256_file(&path).is_ok_and(|h| h == entry.sha256);
        if ok {
            return Ok(());
        }
        let read_only = "; the cache is read-only, so the file was left in place: remove it where the cache is writable and download it again";
        if matches!(lock, Locked::ReadOnly) {
            // No lock (a read-only cache): never delete without it, only report.
            return Err(Error::new(
                ErrorCategory::VerificationFailed,
                format!("model '{id}' does not match its SHA-256{read_only}"),
            ));
        }
        if fs::remove_file(&path).is_err() {
            return Err(Error::new(
                ErrorCategory::VerificationFailed,
                format!("model '{id}' does not match its SHA-256{read_only}"),
            ));
        }
        Err(Error::new(
            ErrorCategory::VerificationFailed,
            format!(
                "model '{id}' does not match its SHA-256: the file was removed, download it again"
            ),
        ))
    }

    /// Removes what [`list`](Self::list) calls stale, with the lock files of stale hashes and the
    /// model directories that end up empty, and returns the removed paths relative to the cache
    /// root. Never touches a current file, a current `.part`, a loose file or a symlink.
    pub fn prune(&self) -> Result<Vec<PathBuf>, Error> {
        let root = self.existing_root()?;
        let mut removed = Vec::new();
        let relative = |p: &Path| p.strip_prefix(&root).unwrap_or(p).to_path_buf();
        for f in entries(&root) {
            if !f.stale {
                continue;
            }
            let current = registry::find(&f.id);
            let owns_current_name = current.is_some_and(|c| {
                f.path.file_name().and_then(|n| n.to_str()) == Some(&format!("{}.bin", c.sha256))
            });
            let Some(current) = current.filter(|_| owns_current_name) else {
                // A stale hash or a removed ID: no downloader works on it.
                if fs::remove_file(&f.path).is_ok() {
                    removed.push(relative(&f.path));
                }
                continue;
            };
            // A current name of the wrong size: re-check it under the model's lock.
            let lock = cache::lock(&root, &f.id, &current.sha256, false, true, &mut || {})?;
            if matches!(lock, Locked::Held(_))
                && cache::is_regular(&f.path)
                && fs::metadata(&f.path).map(|m| m.len()).ok() != Some(current.size)
                && fs::remove_file(&f.path).is_ok()
            {
                removed.push(relative(&f.path));
            }
        }
        // `remove_dir` only succeeds on an empty directory; a downloader's mkdir-then-lock is retried.
        for (_, dir) in sorted_dir(&root.join("models")) {
            if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                let _ = fs::remove_dir(&dir);
            }
        }
        Ok(removed)
    }
}

/// The entry for a Model ID, or `unknown_model` (with a `./<name>` hint when such a file exists).
pub(crate) fn require(id: &str) -> Result<&'static ModelEntry, Error> {
    registry::find(id).ok_or_else(|| {
        let hint = if Path::new(id).is_file() {
            format!(" A file named '{id}' exists here: pass './{id}' to use it as a custom model.")
        } else {
            String::new()
        };
        Error::new(
            ErrorCategory::UnknownModel,
            format!("'{id}' is not a model ID in the registry (a custom model is a path containing '/').{hint}"),
        )
    })
}

/// The size of a present file: a regular file (never a symlink) of the registry's size.
pub(crate) fn present_size(file: &Path, entry: &ModelEntry) -> Option<u64> {
    if !cache::is_regular(file) {
        return None;
    }
    fs::metadata(file)
        .ok()
        .map(|m| m.len())
        .filter(|n| *n == entry.size)
}

/// Every `models/<dir>/<64 hex>.(bin|bin.part|lock)` below the root; directories and files that are
/// symlinks are skipped. A `.lock` is stale when its hash is not the directory's current one.
fn entries(root: &Path) -> Vec<Found> {
    let mut out = Vec::new();
    for (id, dir) in sorted_dir(&root.join("models")) {
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let current = registry::find(&id);
        for (name, path) in sorted_dir(&dir) {
            let Some((hash, kind)) = is_entry_name(&name) else {
                continue;
            };
            if !cache::is_regular(&path) {
                continue;
            }
            let is_current = current.is_some_and(|c| c.sha256 == hash);
            let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            // The current file is stale when its size is wrong; a current .part or .lock never is.
            let stale =
                !is_current || (kind == Kind::Bin && current.is_some_and(|c| c.size != bytes));
            out.push(Found {
                id: id.clone(),
                kind,
                path,
                bytes,
                stale,
            });
        }
    }
    out
}

pub(crate) fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
