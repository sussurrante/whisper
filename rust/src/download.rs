//! One model download (ADR 0003): check, lock, check again, resume, verify, rename.
use crate::cache::{self, Locked};
use crate::error::{Error, ErrorCategory};
use crate::http;
use crate::models::{Models, hex, present_size, require};
use crate::registry::ModelEntry;
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const CHUNK: usize = 64 * 1024;
/// A transfer slower than this once the grace period has passed is cut off like an interruption: a
/// per-read timeout alone would never end a drip.
const MIN_BYTES_PER_SECOND: f64 = 8192.0;
const GRACE: Duration = Duration::from_secs(30);

fn fail(category: ErrorCategory, message: String) -> Error {
    Error::new(category, message)
}

fn too_slow(received: u64, elapsed: Duration) -> bool {
    elapsed > GRACE && (received as f64 / elapsed.as_secs_f64()) < MIN_BYTES_PER_SECOND
}

impl Models {
    /// Downloads a model into the cache: staged as `<sha256>.bin.part`, resumed from there, held
    /// under the model's exclusive `flock` (shared with the PHP SDK), named `<sha256>.bin` only
    /// once its SHA-256 verified. A model that is present already needs no network: nothing happens,
    /// offline or not. `progress` gets `(bytes done, bytes total)`.
    ///
    /// Failures: `unknown_model`; `offline` (not cached and offline mode is on: the builder's
    /// `offline`, else `HF_HUB_OFFLINE`); `cache_unusable`; `insufficient_disk_space`;
    /// `download_failed` (an interruption keeps the `.part` for the next call, which resumes it);
    /// `verification_failed` (the download is discarded).
    pub fn download(
        &self,
        id: &str,
        mut progress: impl FnMut(u64, Option<u64>),
    ) -> Result<(), Error> {
        let entry = require(id)?;
        let root = self.cache_root()?;
        let dir = cache::model_dir(&root, id);
        let final_path = dir.join(format!("{}.bin", entry.sha256));
        if present_size(&final_path, entry).is_some() {
            return Ok(());
        }
        if self.is_offline() {
            return Err(fail(
                ErrorCategory::Offline,
                format!(
                    "model '{id}' is not in the cache and offline mode is on (HF_HUB_OFFLINE): download it while online"
                ),
            ));
        }
        let Locked::Held(_lock) = cache::lock(&root, id, &entry.sha256, true, false, &mut || {})?
        else {
            unreachable!("a lock that creates its directory is held or an error");
        };
        // A second downloader that waited finds the file the first one left.
        if present_size(&final_path, entry).is_some() {
            return Ok(());
        }
        if fs::symlink_metadata(&final_path).is_ok() {
            let _ = fs::remove_file(&final_path); // the wrong size, or a symlink: never trusted
        }
        self.fetch(entry, &dir, &final_path, &mut progress)
    }

    fn is_offline(&self) -> bool {
        self.config.offline.unwrap_or_else(|| {
            std::env::var("HF_HUB_OFFLINE").is_ok_and(|v| {
                ["1", "on", "yes", "true"].contains(&v.to_ascii_lowercase().as_str())
            })
        })
    }

    fn url(&self, entry: &ModelEntry) -> String {
        let base = self
            .config
            .hf_endpoint
            .clone()
            .or_else(|| std::env::var("HF_ENDPOINT").ok())
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| "https://huggingface.co".into());
        let s = &entry.source;
        format!(
            "{}/{}/resolve/{}/{}",
            base.trim_end_matches('/'),
            s.repo,
            s.revision,
            s.file
        )
    }

    fn token(&self) -> Result<Option<String>, Error> {
        let token = self
            .config
            .hf_token
            .clone()
            .or_else(|| std::env::var("HF_TOKEN").ok())
            .filter(|t| !t.is_empty());
        if token
            .as_deref()
            .is_some_and(|t| t.bytes().any(|b| b <= 0x20 || b == 0x7f))
        {
            return Err(fail(
                ErrorCategory::InvalidOptions,
                "the Hugging Face token holds whitespace or a control character".into(),
            ));
        }
        Ok(token)
    }

    fn fetch(
        &self,
        entry: &ModelEntry,
        dir: &Path,
        final_path: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), Error> {
        let id = entry.id.as_str();
        let size = entry.size;
        let part = dir.join(format!("{}.bin.part", entry.sha256));
        if fs::symlink_metadata(&part).is_ok_and(|m| m.file_type().is_symlink()) {
            let _ = fs::remove_file(&part);
        }
        let mut have = if cache::is_regular(&part) {
            fs::metadata(&part).map(|m| m.len()).unwrap_or(0)
        } else {
            0
        };
        if have > size {
            let _ = fs::remove_file(&part);
            have = 0;
        }
        let mut hasher = Sha256::new();
        if have > 0 {
            // Resume: the .part is re-hashed, then the transfer continues behind it.
            let mut file = fs::File::open(&part).map_err(|e| unusable(&part, e))?;
            let mut buf = vec![0u8; CHUNK];
            loop {
                let n = file.read(&mut buf).map_err(|e| unusable(&part, e))?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
        }
        if have < size {
            let token = self.token()?;
            let response = http::open(&self.url(entry), have, token.as_deref())?;
            if response.status == 200 && have > 0 {
                // The server ignored the Range header: start again, never append to a stale prefix.
                have = 0;
                hasher = Sha256::new();
            } else if response.status == 206
                && !starts_at(response.content_range.as_deref().unwrap_or(""), have)
            {
                return Err(fail(
                    ErrorCategory::DownloadFailed,
                    format!(
                        "the server answered the ranged request for '{id}' with a different range: {}",
                        response.content_range.as_deref().unwrap_or("none")
                    ),
                ));
            }
            let mut out = OpenOptions::new()
                .create(true)
                .write(true)
                .append(have > 0)
                .truncate(have == 0)
                .open(&part)
                .map_err(|e| unusable(&part, e))?;
            self.copy(
                response.body,
                &mut out,
                &mut hasher,
                have,
                size,
                id,
                progress,
                &part,
            )?;
            out.sync_all().map_err(|e| unusable(&part, e))?; // durable before the rename names it verified
        }
        progress(size, Some(size));
        if hex(&hasher.finalize()) != entry.sha256 {
            let _ = fs::remove_file(&part);
            return Err(fail(
                ErrorCategory::VerificationFailed,
                format!("model '{id}' failed its SHA-256 check: the download was discarded"),
            ));
        }
        fs::rename(&part, final_path).map_err(|e| {
            fail(
                ErrorCategory::CacheUnusable,
                format!(
                    "cannot move {} to {}: {e}",
                    part.display(),
                    final_path.display()
                ),
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn copy(
        &self,
        mut body: Box<dyn Read>,
        out: &mut fs::File,
        hasher: &mut Sha256,
        mut have: u64,
        size: u64,
        id: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
        part: &Path,
    ) -> Result<(), Error> {
        let began = Instant::now();
        let mut received = 0u64;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    return Err(fail(
                        ErrorCategory::DownloadFailed,
                        format!(
                            "the connection for '{id}' failed after {have} of {size} bytes ({e}); the partial file is kept and the next download resumes it"
                        ),
                    ));
                }
            };
            if have + n as u64 > size {
                // Not resumable: the next try would meet the same too-long body. Start clean.
                let _ = fs::remove_file(part);
                return Err(fail(
                    ErrorCategory::VerificationFailed,
                    format!(
                        "the server sent more than the {size} bytes the registry lists for '{id}'"
                    ),
                ));
            }
            out.write_all(&buf[..n]).map_err(|e| {
                if e.kind() == std::io::ErrorKind::StorageFull {
                    fail(
                        ErrorCategory::InsufficientDiskSpace,
                        format!("writing the download of '{id}' failed: the disk is full"),
                    )
                } else {
                    unusable(part, e)
                }
            })?;
            hasher.update(&buf[..n]);
            have += n as u64;
            received += n as u64;
            if too_slow(received, began.elapsed()) {
                return Err(fail(
                    ErrorCategory::DownloadFailed,
                    format!(
                        "the transfer of '{id}' is too slow ({received} bytes in {:.0} s, below {MIN_BYTES_PER_SECOND} bytes/s): the partial file is kept and the next download resumes it",
                        began.elapsed().as_secs_f64()
                    ),
                ));
            }
            progress(have, Some(size));
        }
        if have < size {
            return Err(fail(
                ErrorCategory::DownloadFailed,
                format!(
                    "the connection for '{id}' closed after {have} of {size} bytes; the partial file is kept and the next download resumes it"
                ),
            ));
        }
        Ok(())
    }
}

fn unusable(path: &Path, e: std::io::Error) -> Error {
    fail(
        ErrorCategory::CacheUnusable,
        format!(
            "cannot write {} ({e}): pass another `cache_root` to the builder or set {}",
            path.display(),
            cache::ENV
        ),
    )
}

fn starts_at(content_range: &str, from: u64) -> bool {
    content_range
        .strip_prefix("bytes ")
        .and_then(|r| r.split('-').next())
        .and_then(|n| n.parse::<u64>().ok())
        == Some(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drip_is_cut_off_only_after_the_grace_period() {
        assert!(!too_slow(10, Duration::from_secs(29)));
        assert!(too_slow(10, Duration::from_secs(31)));
        assert!(!too_slow(10_000_000, Duration::from_secs(31)));
    }

    #[test]
    fn a_resume_must_continue_where_it_asked() {
        assert!(starts_at("bytes 1000-2000/2001", 1000));
        assert!(!starts_at("bytes 0-2000/2001", 1000));
        assert!(!starts_at("", 1000));
    }
}
