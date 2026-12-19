//! The External decoder: a user-installed ffmpeg, invoked and never linked. It decodes what
//! the built-in formats do not (M4A/AAC, Opus, audio from video) straight to 16 kHz mono
//! f32 on its stdout, so its output is held only as 16 kHz mono as well.
//!
//! It is used only when no built-in format matched. A file the built-in decoder recognised
//! and then failed on is `audio_corrupt` and is never retried here (#19 Q4).
use super::{Decoded, ExternalDecoder, SAMPLE_RATE};
use crate::error::Error;
use crate::run::Poller;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

enum Resolved {
    Off,
    NotFound,
    Use(PathBuf),
}

fn resolve(setting: &ExternalDecoder, path_var: Option<&OsStr>) -> Resolved {
    match setting {
        ExternalDecoder::Off => Resolved::Off,
        ExternalDecoder::Path(p) => Resolved::Use(p.clone()),
        ExternalDecoder::Auto => path_var
            .and_then(|p| find_on_path("ffmpeg", p))
            .map_or(Resolved::NotFound, Resolved::Use),
    }
}

fn find_on_path(name: &str, path_var: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .map(|d| d.join(name))
        .find(|f| is_executable(f))
}

fn is_executable(f: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    f.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn available(setting: &ExternalDecoder) -> bool {
    matches!(
        resolve(setting, std::env::var_os("PATH").as_deref()),
        Resolved::Use(_)
    )
}

pub fn decode_path(
    path: &Path,
    setting: &ExternalDecoder,
    why: &str,
    poller: &Poller,
) -> Result<Decoded, Error> {
    match resolve(setting, std::env::var_os("PATH").as_deref()) {
        Resolved::Off | Resolved::NotFound => Err(unsupported(why)),
        Resolved::Use(exe) => run(&exe, path, poller),
    }
}

pub fn decode_bytes(
    bytes: &[u8],
    setting: &ExternalDecoder,
    why: &str,
    poller: &Poller,
) -> Result<Decoded, Error> {
    match resolve(setting, std::env::var_os("PATH").as_deref()) {
        Resolved::Off | Resolved::NotFound => Err(unsupported(why)),
        Resolved::Use(exe) => {
            // A file, not a pipe: an M4A with its index at the end cannot be read from one.
            let spool = Spool::new(bytes)?;
            run(&exe, &spool.0, poller)
        }
    }
}

fn unsupported(why: &str) -> Error {
    Error::new(
        "audio_unsupported",
        format!("{why}; no external decoder is available for other formats"),
    )
}

fn failed(msg: impl Into<String>) -> Error {
    Error::new("decoder_failed", msg)
}

/// A buffer written to a private temporary file, deleted when dropped.
struct Spool(PathBuf);

impl Spool {
    fn new(bytes: &[u8]) -> Result<Spool, Error> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "sussurrante-whisper-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| {
                failed(format!(
                    "cannot spool the buffer to {}: {e}",
                    path.display()
                ))
            })?;
        let spool = Spool(path);
        f.write_all(bytes)
            .map_err(|e| failed(format!("cannot spool the buffer: {e}")))?;
        Ok(spool)
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Kills and reaps the child if the call ends early.
struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(exe: &Path, input: &Path, poller: &Poller) -> Result<Decoded, Error> {
    let mut arg = std::ffi::OsString::from("file:");
    arg.push(input);
    let child = Command::new(exe)
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(arg)
        .args(["-vn", "-sn", "-dn", "-ac", "1", "-ar"])
        .arg(SAMPLE_RATE.to_string())
        .args(["-f", "f32le", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| failed(format!("cannot run {}: {e}", exe.display())))?;
    let mut child = Reap(child);
    let mut stdout = child.0.stdout.take().expect("piped");
    let mut stderr = child.0.stderr.take().expect("piped");
    // stderr on its own thread, so a chatty child cannot fill its pipe and stall; only the
    // first 4 KiB are kept, for the message.
    let errors = std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut buf) {
            if kept.len() < 4096 {
                kept.extend_from_slice(&buf[..n.min(4096 - kept.len())]);
            }
        }
        String::from_utf8_lossy(&kept).trim().to_string()
    });
    // stdout on another, so the run can poll while the decoder is silent (a slow start, a
    // hang): the poll runs on this thread, between reads and every 10 ms while none arrive.
    let (tx, rx) = std::sync::mpsc::sync_channel::<std::io::Result<Vec<u8>>>(4);
    let reader = std::thread::spawn(move || {
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let sent = match stdout.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => tx.send(Ok(buf[..n].to_vec())),
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            if sent.is_err() {
                return;
            }
        }
    });

    let mut samples: Vec<f32> = Vec::new();
    let mut carry: Vec<u8> = Vec::new();
    loop {
        poller.check()?;
        let chunk = match rx.recv_timeout(std::time::Duration::from_millis(10)) {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => return Err(failed(format!("reading the decoder's output: {e}"))),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        carry.extend_from_slice(&chunk);
        let whole = carry.len() / 4 * 4;
        samples.extend(carry[..whole].as_chunks::<4>().0.iter().map(|b| {
            let s = f32::from_le_bytes(*b);
            if s.is_finite() {
                s
            } else {
                0.0
            }
        }));
        carry.drain(..whole);
    }
    let _ = reader.join();
    let status = child
        .0
        .wait()
        .map_err(|e| failed(format!("waiting for the decoder: {e}")))?;
    let message = errors.join().unwrap_or_default();
    if !status.success() {
        return Err(failed(format!(
            "{} exited with {status}: {message}",
            exe.display()
        )));
    }
    Ok(Decoded {
        samples,
        decoder: "external",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_finds_ffmpeg_only_on_the_path_it_is_given() {
        let dir = std::env::temp_dir().join(format!("wsp-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("ffmpeg");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        // Not executable yet: not found.
        assert!(matches!(
            resolve(&ExternalDecoder::Auto, Some(dir.as_os_str())),
            Resolved::NotFound
        ));
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            resolve(&ExternalDecoder::Auto, Some(dir.as_os_str())),
            Resolved::Use(p) if p == exe
        ));
        assert!(matches!(
            resolve(&ExternalDecoder::Auto, None),
            Resolved::NotFound
        ));
        assert!(matches!(
            resolve(&ExternalDecoder::Off, Some(dir.as_os_str())),
            Resolved::Off
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
