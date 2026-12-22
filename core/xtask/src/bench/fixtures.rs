//! The benchmark's audio (#22 Q10): where each fixture comes from, its SHA-256 and its duration.
//! Nothing here is committed: files live in the cache. `jfk.wav` is fetched; `en_long_3m` and
//! `it_30s` are supplied by the maintainer in `<cache>/bench-fixtures/`; the MP3 copy is derived
//! from `en_long_3m` with ffmpeg. An indicative run may stand in for a missing `en_long_3m` by
//! repeating `en_clean`, labelled synthetic; a published run never does.
use super::plan::{Fixture, Where};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq)]
pub enum Provenance {
    Fetched,
    Supplied,
    Derived,
    /// Built by repeating another fixture: for indicative runs only.
    Synthetic(String),
}

impl Provenance {
    pub fn label(&self) -> String {
        match self {
            Provenance::Fetched => "fetched".into(),
            Provenance::Supplied => "supplied".into(),
            Provenance::Derived => "derived".into(),
            Provenance::Synthetic(how) => format!("synthetic: {how}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub duration_ms: u64,
    pub provenance: Provenance,
    pub language: Option<String>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn le16(b: &[u8], at: usize) -> u32 {
    u16::from_le_bytes([b[at], b[at + 1]]) as u32
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// `(sample rate, bytes per frame, data offset, data length)` of a PCM WAV.
fn wav_layout(b: &[u8]) -> Result<(u32, u32, usize, usize), String> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let (mut at, mut fmt) = (12usize, None);
    while at + 8 <= b.len() {
        let size = le32(b, at + 4) as usize;
        match &b[at..at + 4] {
            b"fmt " if at + 8 + 16 <= b.len() => {
                let (channels, rate, bits) = (le16(b, at + 10), le32(b, at + 12), le16(b, at + 22));
                fmt = Some((rate, channels * bits / 8));
            }
            b"data" => {
                let (rate, frame) = fmt.ok_or("data chunk before fmt")?;
                let len = size.min(b.len() - (at + 8));
                return Ok((rate, frame.max(1), at + 8, len));
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    Err("no data chunk".into())
}

pub fn wav_duration_ms(bytes: &[u8]) -> Result<u64, String> {
    let (rate, frame, _, len) = wav_layout(bytes)?;
    Ok((len as u64 / frame as u64) * 1000 / rate as u64)
}

/// A PCM WAV of exactly `seconds` made by repeating the samples of `src` (and cutting the last
/// repeat), in the same format.
pub fn repeat_wav(src: &[u8], seconds: u32) -> Result<Vec<u8>, String> {
    let (rate, frame, off, len) = wav_layout(src)?;
    if len == 0 {
        return Err("the source has no samples".into());
    }
    let want = (rate as usize * seconds as usize) * frame as usize;
    let data: Vec<u8> = src[off..off + len]
        .iter()
        .copied()
        .cycle()
        .take(want)
        .collect();
    let mut out = Vec::with_capacity(44 + want);
    out.extend_from_slice(&src[..off - 4]); // RIFF header, fmt chunk(s), the "data" tag
    out.extend_from_slice(&(want as u32).to_le_bytes());
    out.extend_from_slice(&data);
    let riff = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&riff.to_le_bytes());
    Ok(out)
}

fn resolved(
    f: &Fixture,
    path: PathBuf,
    provenance: Provenance,
    duration_ms: u64,
) -> Result<Resolved, String> {
    let sha256 = sha256_hex(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
    Ok(Resolved {
        name: f.name.clone(),
        path,
        sha256,
        duration_ms,
        provenance,
        language: f.language.clone(),
    })
}

/// Resolves one fixture, in plan order (a derived or repeated fixture needs its source resolved
/// first). `Err` carries the reason it is missing.
pub fn resolve(
    f: &Fixture,
    done: &[Resolved],
    cache: &Path,
    allow_synthetic: bool,
    ffmpeg: Option<&Path>,
) -> Result<Resolved, String> {
    let supplied = cache.join("bench-fixtures").join(&f.file);
    match &f.origin {
        Where::Fetched => {
            let p = cache.join("fixtures").join(&f.file);
            let ms = wav_duration_ms(&fs::read(&p).map_err(|_| {
                format!("{} is not fetched (cargo xtask core fetch)", p.display())
            })?)?;
            resolved(f, p, Provenance::Fetched, ms)
        }
        Where::Supplied if supplied.is_file() => {
            let ms = wav_duration_ms(&fs::read(&supplied).map_err(|e| e.to_string())?)?;
            resolved(f, supplied, Provenance::Supplied, ms)
        }
        Where::Supplied => match (&f.fallback, allow_synthetic) {
            (Some((of, seconds)), true) => {
                let src = done
                    .iter()
                    .find(|d| &d.name == of)
                    .ok_or(format!("{} needs {of}", f.name))?;
                let out = cache.join("bench-fixtures/synthetic").join(&f.file);
                fs::create_dir_all(out.parent().expect("has a parent"))
                    .map_err(|e| e.to_string())?;
                let wav = repeat_wav(&fs::read(&src.path).map_err(|e| e.to_string())?, *seconds)?;
                fs::write(&out, &wav).map_err(|e| e.to_string())?;
                resolved(
                    f,
                    out,
                    Provenance::Synthetic(format!("{of} repeated to {seconds} s")),
                    wav_duration_ms(&wav)?,
                )
            }
            _ => Err(format!(
                "{} is not supplied: put it in {}",
                f.name,
                supplied.display()
            )),
        },
        Where::Derived(from) => {
            let src = done
                .iter()
                .find(|d| &d.name == from)
                .ok_or(format!("{} needs {from}, which is missing", f.name))?;
            let ffmpeg = ffmpeg.ok_or(format!(
                "{} needs ffmpeg to encode it from {from}, and none is installed",
                f.name
            ))?;
            let out = cache.join("bench-fixtures/derived").join(&f.file);
            fs::create_dir_all(out.parent().expect("has a parent")).map_err(|e| e.to_string())?;
            let ok = Command::new(ffmpeg)
                .args(["-y", "-v", "error", "-i"])
                .arg(&src.path)
                .args(["-map_metadata", "-1", "-c:a", "libmp3lame", "-b:a", "128k"])
                .arg(&out)
                .status()
                .map_err(|e| e.to_string())?
                .success();
            if !ok {
                return Err(format!("ffmpeg could not encode {}", f.file));
            }
            let mut r = resolved(f, out, Provenance::Derived, src.duration_ms)?;
            if matches!(src.provenance, Provenance::Synthetic(_)) {
                r.provenance = Provenance::Synthetic(format!("derived from the synthetic {from}"));
            }
            Ok(r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16 kHz mono s16 WAV of `n` samples counting up.
    fn wav(n: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + n * 2).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&16000u32.to_le_bytes());
        b.extend_from_slice(&32000u32.to_le_bytes());
        for v in [2u16, 16] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(n * 2).to_le_bytes());
        for i in 0..n {
            b.extend_from_slice(&(i as u16).to_le_bytes());
        }
        b
    }

    #[test]
    fn duration_is_samples_over_rate() {
        assert_eq!(wav_duration_ms(&wav(16000)).unwrap(), 1000);
        assert_eq!(wav_duration_ms(&wav(8000)).unwrap(), 500);
        assert!(wav_duration_ms(b"not a wav at all").is_err());
    }

    #[test]
    fn repeating_makes_exactly_the_wanted_length_in_the_same_format() {
        let src = wav(16000 * 11 / 10); // 1.1 s
        let long = repeat_wav(&src, 5).unwrap();
        assert_eq!(wav_duration_ms(&long).unwrap(), 5000);
        assert_eq!(
            &long[8..36],
            &src[8..36],
            "the format chunk is the source's"
        );
        let riff = u32::from_le_bytes(long[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff, long.len() - 8, "the RIFF size is consistent");
        // The samples run on from the cut: the cycle repeats, it is not restarted per second.
        assert_eq!(&long[44..46], &src[44..46]);
    }

    #[test]
    fn a_synthetic_fixture_is_labelled_and_only_built_when_allowed() {
        let cache = tempfile::tempdir().unwrap();
        fs::create_dir_all(cache.path().join("fixtures")).unwrap();
        fs::write(cache.path().join("fixtures/jfk.wav"), wav(16000)).unwrap();
        let plan = super::super::plan::parse(
            include_str!("../../../../bench/plan.json"),
            &[
                "tiny",
                "base",
                "small",
                "large-v3-turbo",
                "large-v3-turbo-q5_0",
            ]
            .map(String::from),
        )
        .unwrap();
        let clean = resolve(&plan.fixtures[0], &[], cache.path(), false, None).unwrap();
        assert_eq!(clean.provenance, Provenance::Fetched);
        assert_eq!(clean.duration_ms, 1000);

        let refused = resolve(
            &plan.fixtures[1],
            std::slice::from_ref(&clean),
            cache.path(),
            false,
            None,
        )
        .unwrap_err();
        assert!(
            refused.contains("not supplied") && refused.contains("bench-fixtures"),
            "{refused}"
        );

        let long = resolve(
            &plan.fixtures[1],
            std::slice::from_ref(&clean),
            cache.path(),
            true,
            None,
        )
        .unwrap();
        assert_eq!(long.duration_ms, 180_000);
        assert!(
            matches!(&long.provenance, Provenance::Synthetic(s) if s.contains("en_clean repeated"))
        );

        // A supplied file wins, and is labelled supplied.
        fs::write(
            cache.path().join("bench-fixtures/en_long_3m.wav"),
            wav(32000),
        )
        .unwrap();
        let real = resolve(&plan.fixtures[1], &[clean], cache.path(), true, None).unwrap();
        assert_eq!(
            (real.provenance, real.duration_ms),
            (Provenance::Supplied, 2000)
        );
    }

    #[test]
    fn the_mp3_copy_needs_its_source_and_ffmpeg() {
        let cache = tempfile::tempdir().unwrap();
        let plan = super::super::plan::parse(
            include_str!("../../../../bench/plan.json"),
            &[
                "tiny",
                "base",
                "small",
                "large-v3-turbo",
                "large-v3-turbo-q5_0",
            ]
            .map(String::from),
        )
        .unwrap();
        let e = resolve(&plan.fixtures[3], &[], cache.path(), true, None).unwrap_err();
        assert!(e.contains("en_long_3m"), "{e}");
    }
}
