//! Where the Model cache lives and how it is locked (ADR 0003). The layout is
//! `<root>/models/<id>/<sha256>.bin`, a download in progress is `<sha256>.bin.part` beside it, and
//! the per-model lock is the exclusive `flock(2)` on `<sha256>.lock` there, the same file and the
//! same kind of lock the PHP SDK takes, so the two never write one model at once.
use crate::error::{Error, ErrorCategory};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

pub(crate) const ENV: &str = "SUSSURRANTE_WHISPER_CACHE";

fn cache_unusable(message: String) -> Error {
    Error::new(ErrorCategory::CacheUnusable, message)
}

/// An explicit root, then `SUSSURRANTE_WHISPER_CACHE`, then `$XDG_CACHE_HOME/sussurrante-whisper`
/// when that is absolute, then `~/.cache/sussurrante-whisper` (on macOS too).
pub(crate) fn resolve_root(explicit: Option<&Path>) -> Result<PathBuf, Error> {
    if let Some(p) = explicit {
        if p.as_os_str().is_empty() || p.to_string_lossy().contains('\0') {
            return Err(cache_unusable(
                "the cache root is empty or holds a NUL byte".into(),
            ));
        }
        return Ok(p.to_path_buf());
    }
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(env) = var(ENV) {
        return Ok(PathBuf::from(env));
    }
    if let Some(xdg) = var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Ok(xdg.join("sussurrante-whisper"));
    }
    if let Some(home) = var("HOME") {
        return Ok(PathBuf::from(home).join(".cache/sussurrante-whisper"));
    }
    Err(cache_unusable(format!(
        "cannot work out the model cache root (no HOME): pass `cache_root` to the builder or set {ENV}"
    )))
}

pub(crate) fn model_dir(root: &Path, id: &str) -> PathBuf {
    root.join("models").join(id)
}

pub(crate) fn create_model_dir(root: &Path, id: &str) -> Result<PathBuf, Error> {
    let dir = model_dir(root, id);
    fs::create_dir_all(&dir).map_err(|e| {
        cache_unusable(format!(
            "cannot create {} ({e}; is the cache root a file, or not writable?): pass another `cache_root` to the builder or set {ENV}",
            dir.display()
        ))
    })?;
    Ok(dir)
}

/// A regular file that is not a symlink: ADR 0003 has no symlinks, so one is no cache entry.
pub(crate) fn is_regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// A held per-model lock; closing the file (dropping this) releases it, and the kernel drops it if
/// the process dies. A leftover `.lock` file is harmless.
pub(crate) struct ModelLock {
    _file: File,
}

pub(crate) enum Locked {
    #[allow(dead_code)] // held for its drop: the file closes and the lock goes
    Held(ModelLock),
    /// No such model directory (and none was to be created).
    NoDir,
    /// The lock file cannot be opened for writing (a read-only cache) and the caller can do without.
    ReadOnly,
}

/// Takes the exclusive `flock` on `<dir>/<sha256>.lock`, creating the model directory first when
/// `create`. When the lock would block, `on_wait` runs once before waiting. The directory can vanish
/// between making it and opening the lock (a `prune` removing empty directories), so that step is
/// retried. With `optional` (verify and prune, which also have to work on a read-only cache) a lock
/// file that cannot be opened for writing is [`Locked::ReadOnly`] instead of an error.
pub(crate) fn lock(
    root: &Path,
    id: &str,
    sha256: &str,
    create: bool,
    optional: bool,
    on_wait: &mut dyn FnMut(),
) -> Result<Locked, Error> {
    for _ in 0..5 {
        let dir = if create {
            create_model_dir(root, id)?
        } else {
            model_dir(root, id)
        };
        if !dir.is_dir() {
            return Ok(Locked::NoDir);
        }
        let path = dir.join(format!("{sha256}.lock"));
        // Create without truncating, as PHP's `fopen($path, 'c')`.
        let file = match OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if optional && is_read_only(&e) => return Ok(Locked::ReadOnly),
            Err(_) => continue,
        };
        // `File::lock` is `flock(2)` on Linux and macOS: checked in std 1.89.0 (the MSRV, where it
        // was stabilised) and 1.100.1, `library/std/src/sys/fs/unix.rs`, so this conflicts with PHP's
        // `flock()` and no fcntl fallback is needed (#60).
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                on_wait();
                file.lock()
                    .map_err(|e| cache_unusable(format!("cannot lock {}: {e}", path.display())))?;
            }
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(cache_unusable(format!(
                    "cannot lock {}: {e}",
                    path.display()
                )));
            }
        }
        if dir.is_dir() {
            return Ok(Locked::Held(ModelLock { _file: file }));
        }
    }
    Err(cache_unusable(format!(
        "cannot open the lock file in {}: pass another `cache_root` to the builder or set {ENV}",
        model_dir(root, id).display()
    )))
}

fn is_read_only(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
    )
}
