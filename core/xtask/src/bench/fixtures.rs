//! The benchmark's audio (#22 Q10): where each fixture comes from, its SHA-256 and its duration.
//! Nothing here is committed: files live in the cache. `jfk.wav` is fetched by `core fetch`;
//! `en_long_3m` and `it_30s` are cut from public recordings the plan pins (URL, licence and the
//! SHA-256 of the downloaded file, which is verified before every cut); the MP3 copy is derived
//! from `en_long_3m` with ffmpeg. An indicative run may stand in for an `en_long_3m` it cannot
//! fetch by repeating `en_clean`, labelled synthetic; a published run never does.
use super::plan::{Fixture, Pinned, Where};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, PartialEq)]
pub enum Provenance {
    Fetched,
    /// Cut from a pinned public recording.
    Pinned,
    Derived,
    /// Built by repeating another fixture: for indicative runs only.
    Synthetic(String),
}

impl Provenance {
    pub fn label(&self) -> String {
        match self {
            Provenance::Fetched => "fetched".into(),
            Provenance::Pinned => "pinned".into(),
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
    /// For a pinned fixture: what it was cut from and under what licence.
    pub source: Option<Source>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub url: String,
    pub sha256: String,
    pub page: String,
    pub licence: String,
    /// Whether the WAV's SHA-256 is the one the plan records for ffmpeg 6.1.1. A difference is
    /// not an error (another ffmpeg may write other bytes); it is recorded.
    pub matches_reference: Option<bool>,
}

/// Fetches `url` to `dest`, which must hold bytes with the SHA-256 `sha256`:
/// `(url, dest, sha256, what)`. Production passes `crate::fetch::download`; tests pass a copy.
pub type Download<'a> = &'a dyn Fn(&str, &Path, &str, &str) -> Result<(), String>;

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

/// `(format tag, channels, sample rate, bits per sample)` of a WAV's `fmt ` chunk.
fn wav_format(b: &[u8]) -> Result<(u32, u32, u32, u32), String> {
    wav_layout(b)?;
    let mut at = 12usize;
    while at + 8 <= b.len() {
        let size = le32(b, at + 4) as usize;
        if &b[at..at + 4] == b"fmt " && at + 8 + 16 <= b.len() {
            return Ok((
                le16(b, at + 8),
                le16(b, at + 10),
                le32(b, at + 12),
                le16(b, at + 22),
            ));
        }
        at += 8 + size + (size & 1);
    }
    Err("no fmt chunk".into())
}

/// Seconds-long windows that must carry speech-level energy (RMS of the s16 samples), and the
/// share of them that must.
const ACTIVE_RMS: f64 = 200.0;
const ACTIVE_SHARE: f64 = 0.9;

/// What a speech fixture must be whatever the words are: a 16 kHz mono 16-bit PCM WAV of exactly
/// `expect_ms`, whose one-second windows are almost all above a speech-level energy (so neither
/// silence, a tone gap, nor a wrong cut passes). Never looks at a transcript.
pub fn check_speech_wav(bytes: &[u8], expect_ms: u64) -> Result<(), String> {
    let (tag, channels, rate, bits) = wav_format(bytes)?;
    if (tag, channels, rate, bits) != (1, 1, 16000, 16) {
        return Err(format!(
            "not 16 kHz mono 16-bit PCM (format {tag}, {channels} channels, {rate} Hz, {bits} bits)"
        ));
    }
    let ms = wav_duration_ms(bytes)?;
    if ms != expect_ms {
        return Err(format!("lasts {ms} ms, the plan says {expect_ms} ms"));
    }
    let (_, _, off, len) = wav_layout(bytes)?;
    let samples: Vec<f64> = bytes[off..off + len]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c) as f64)
        .collect();
    let windows = samples.as_chunks::<16000>().0;
    if windows.is_empty() {
        return Err("shorter than one second".into());
    }
    let active = windows
        .iter()
        .filter(|w| (w.iter().map(|x| x * x).sum::<f64>() / w.len() as f64).sqrt() >= ACTIVE_RMS)
        .count();
    if (active as f64) < ACTIVE_SHARE * windows.len() as f64 {
        return Err(format!(
            "only {active} of {} one-second windows carry speech-level energy (RMS >= {ACTIVE_RMS}): silence or a wrong cut",
            windows.len()
        ));
    }
    Ok(())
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
        source: None,
    })
}

/// The fixtures a run has to resolve: the ones it measures and the ones they derive from, in
/// plan order. A fixture nobody measures is not fetched (a `--quick` run downloads nothing).
pub fn needed(all: &[Fixture], wanted: &[String]) -> Vec<String> {
    let mut need: Vec<String> = wanted.to_vec();
    loop {
        let more: Vec<String> = all
            .iter()
            .filter(|f| need.contains(&f.name))
            .filter_map(|f| match &f.origin {
                Where::Derived(from) if !need.contains(from) => Some(from.clone()),
                _ => None,
            })
            .collect();
        if more.is_empty() {
            break;
        }
        need.extend(more);
    }
    all.iter()
        .filter(|f| need.contains(&f.name))
        .map(|f| f.name.clone())
        .collect()
}

/// What a record's `host.fixtures` says about a measured fixture; a pinned one names its source,
/// licence and the source's SHA-256 so a published report can too.
pub fn facts(r: &Resolved) -> serde_json::Value {
    let mut v = serde_json::json!({
        "sha256": r.sha256,
        "duration_ms": r.duration_ms,
        "provenance": r.provenance.label(),
        "file": r.path.file_name().and_then(|n| n.to_str()).unwrap_or_default(),
    });
    if let Some(s) = &r.source {
        v["source_url"] = s.url.clone().into();
        v["source_sha256"] = s.sha256.clone().into();
        v["source_page"] = s.page.clone().into();
        v["licence"] = s.licence.clone().into();
        v["matches_reference_wav"] = s.matches_reference.into();
    }
    v
}

/// The pinned recording in the cache, verified. A cached file that does not hash to the pin is
/// thrown away and fetched again once; a fetch that does not hash to it is an error.
fn pinned_source(
    f: &Fixture,
    pin: &Pinned,
    cache: &Path,
    download: Download,
) -> Result<PathBuf, String> {
    let ext = Path::new(&pin.url)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");
    let path = cache
        .join("bench-fixtures/sources")
        .join(format!("{}.{ext}", &pin.sha256[..16]));
    let ok = |p: &Path| fs::read(p).is_ok_and(|b| sha256_hex(&b) == pin.sha256);
    if path.is_file() && !ok(&path) {
        fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    if !path.is_file() {
        fs::create_dir_all(path.parent().expect("has a parent")).map_err(|e| e.to_string())?;
        download(&pin.url, &path, &pin.sha256, &format!("fixture {}", f.name))?;
        if !ok(&path) {
            let _ = fs::remove_file(&path);
            return Err(format!(
                "{}: {} does not hash to the pinned {}",
                f.name, pin.url, pin.sha256
            ));
        }
    }
    Ok(path)
}

/// Cuts the pinned stretch to exact samples at 16 kHz mono s16 (resample first, then trim by
/// sample, so the length does not depend on the decoder's priming), then checks the result.
fn pinned(
    f: &Fixture,
    pin: &Pinned,
    cache: &Path,
    ffmpeg: Option<&Path>,
    download: Download,
) -> Result<Resolved, String> {
    let ffmpeg = ffmpeg.ok_or(format!(
        "{} needs ffmpeg to cut it from {}, and none is installed",
        f.name, pin.url
    ))?;
    let source = pinned_source(f, pin, cache, download)?;
    let out = cache.join("bench-fixtures/pinned").join(&f.file);
    fs::create_dir_all(out.parent().expect("has a parent")).map_err(|e| e.to_string())?;
    let filter = format!(
        "aresample=16000,atrim=start_sample={}:end_sample={},asetpts=PTS-STARTPTS",
        pin.start_sample(),
        pin.end_sample()
    );
    let status = Command::new(ffmpeg)
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .args(["-af", &filter, "-ac", "1", "-c:a", "pcm_s16le"])
        .args([
            "-map_metadata",
            "-1",
            "-fflags",
            "+bitexact",
            "-flags:a",
            "+bitexact",
        ])
        .arg(&out)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("ffmpeg could not cut {} from {}", f.file, pin.url));
    }
    let bytes = fs::read(&out).map_err(|e| e.to_string())?;
    check_speech_wav(&bytes, pin.duration_ms as u64)
        .map_err(|e| format!("{} ({}): {e}", f.name, out.display()))?;
    let mut r = resolved(f, out, Provenance::Pinned, pin.duration_ms as u64)?;
    r.source = Some(Source {
        url: pin.url.clone(),
        sha256: pin.sha256.clone(),
        page: pin.page.clone(),
        licence: pin.licence.clone(),
        matches_reference: pin.reference_wav_sha256.as_ref().map(|s| *s == r.sha256),
    });
    Ok(r)
}

/// Resolves one fixture, in plan order (a derived or repeated fixture needs its source resolved
/// first). `Err` carries the reason it is missing.
pub fn resolve(
    f: &Fixture,
    done: &[Resolved],
    cache: &Path,
    allow_synthetic: bool,
    ffmpeg: Option<&Path>,
    download: Download,
) -> Result<Resolved, String> {
    match &f.origin {
        Where::Fetched => {
            let p = cache.join("fixtures").join(&f.file);
            let ms = wav_duration_ms(&fs::read(&p).map_err(|_| {
                format!("{} is not fetched (cargo xtask core fetch)", p.display())
            })?)?;
            resolved(f, p, Provenance::Fetched, ms)
        }
        Where::Pinned(pin) => match pinned(f, pin, cache, ffmpeg, download) {
            Ok(r) => Ok(r),
            Err(e) => match (&f.fallback, allow_synthetic) {
                (Some((of, seconds)), true) => {
                    let src = done
                        .iter()
                        .find(|d| &d.name == of)
                        .ok_or(format!("{} needs {of} ({e})", f.name))?;
                    let out = cache.join("bench-fixtures/synthetic").join(&f.file);
                    fs::create_dir_all(out.parent().expect("has a parent"))
                        .map_err(|e| e.to_string())?;
                    let wav =
                        repeat_wav(&fs::read(&src.path).map_err(|e| e.to_string())?, *seconds)?;
                    fs::write(&out, &wav).map_err(|e| e.to_string())?;
                    resolved(
                        f,
                        out,
                        Provenance::Synthetic(format!(
                            "{of} repeated to {seconds} s, because: {e}"
                        )),
                        wav_duration_ms(&wav)?,
                    )
                }
                _ => Err(e),
            },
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

    fn models() -> Vec<String> {
        [
            "tiny",
            "base",
            "small",
            "large-v3-turbo",
            "large-v3-turbo-q5_0",
        ]
        .map(String::from)
        .to_vec()
    }

    fn committed_plan() -> super::super::plan::Plan {
        super::super::plan::parse(include_str!("../../../../bench/plan.json"), &models()).unwrap()
    }

    fn no_download(_: &str, _: &Path, _: &str, _: &str) -> Result<(), String> {
        Err("offline".into())
    }

    fn ffmpeg() -> PathBuf {
        super::super::on_path("ffmpeg")
            .expect("these tests need ffmpeg, like the External decoder's")
    }

    /// `seconds` of a loud 220 Hz tone as a 16 kHz mono WAV: energetic enough to pass the
    /// speech-energy check, and a stand-in for a recording to cut from.
    fn tone(seconds: u32) -> Vec<u8> {
        let n = seconds * 16000;
        let mut b = wav(0);
        b[40..44].copy_from_slice(&(n * 2).to_le_bytes());
        b[4..8].copy_from_slice(&(36 + n * 2).to_le_bytes());
        for i in 0..n {
            let v = (8000.0 * (i as f64 * 220.0 * std::f64::consts::TAU / 16000.0).sin()) as i16;
            b.extend_from_slice(&v.to_le_bytes());
        }
        b
    }

    /// A pinned fixture cut at 1 s for 3 s from `source`, with a fake downloader that copies
    /// `source` into place and counts its calls.
    fn pinned_fixture(source: &[u8]) -> Fixture {
        Fixture {
            name: "speech".into(),
            file: "speech.wav".into(),
            origin: Where::Pinned(Pinned {
                url: "https://example.invalid/speech.wav".into(),
                sha256: sha256_hex(source),
                page: "https://example.invalid/".into(),
                licence: "public domain (test)".into(),
                start_ms: 1000,
                duration_ms: 3000,
                reference_wav_sha256: None,
            }),
            language: None,
            fallback: None,
            note: String::new(),
        }
    }

    #[test]
    fn a_pinned_fixture_is_fetched_verified_and_cut_to_exact_samples() {
        let cache = tempfile::tempdir().unwrap();
        let src = tone(6);
        let f = pinned_fixture(&src);
        let calls = std::cell::Cell::new(0);
        let dl = |url: &str, dest: &Path, sha: &str, _: &str| {
            calls.set(calls.get() + 1);
            assert_eq!(url, "https://example.invalid/speech.wav");
            assert_eq!(sha, sha256_hex(&src));
            fs::write(dest, &src).map_err(|e| e.to_string())
        };
        let r = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &dl).unwrap();
        assert_eq!(r.provenance, Provenance::Pinned);
        assert_eq!(r.duration_ms, 3000);
        let bytes = fs::read(&r.path).unwrap();
        assert_eq!(wav_duration_ms(&bytes).unwrap(), 3000);
        assert_eq!(r.sha256, sha256_hex(&bytes));
        let s = r.source.as_ref().unwrap();
        assert_eq!(
            (s.url.as_str(), s.sha256.as_str(), s.licence.as_str()),
            (
                "https://example.invalid/speech.wav",
                sha256_hex(&src).as_str(),
                "public domain (test)"
            )
        );
        assert_eq!(s.matches_reference, None);

        // The cut is reproducible, and the second resolve uses the cached source.
        let again = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &dl).unwrap();
        assert_eq!((again.sha256, calls.get()), (r.sha256, 1));
    }

    #[test]
    fn a_source_that_does_not_hash_to_the_pin_is_refused_and_not_kept() {
        let cache = tempfile::tempdir().unwrap();
        let f = pinned_fixture(&tone(6));
        let evil = |_: &str, dest: &Path, _: &str, _: &str| {
            fs::write(dest, tone(5)).map_err(|e| e.to_string())
        };
        let e = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &evil).unwrap_err();
        assert!(e.contains("does not hash to the pinned"), "{e}");
        assert!(!cache
            .path()
            .join("bench-fixtures/pinned/speech.wav")
            .exists());
        assert_eq!(
            fs::read_dir(cache.path().join("bench-fixtures/sources"))
                .unwrap()
                .count(),
            0,
            "the bad bytes are not left in the cache"
        );
    }

    #[test]
    fn a_cached_source_that_was_changed_is_fetched_again() {
        let cache = tempfile::tempdir().unwrap();
        let src = tone(6);
        let f = pinned_fixture(&src);
        let good = |_: &str, dest: &Path, _: &str, _: &str| {
            fs::write(dest, &src).map_err(|e| e.to_string())
        };
        resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &good).unwrap();
        let cached = fs::read_dir(cache.path().join("bench-fixtures/sources"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(&cached, b"tampered").unwrap();
        assert!(resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &no_download).is_err());
        resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &good).unwrap();
        assert_eq!(sha256_hex(&fs::read(&cached).unwrap()), sha256_hex(&src));
    }

    #[test]
    fn a_pinned_fixture_needs_ffmpeg_and_a_cut_inside_the_recording() {
        let cache = tempfile::tempdir().unwrap();
        let src = tone(2); // the cut (1 s to 4 s) runs past the end
        let f = pinned_fixture(&src);
        let good = |_: &str, dest: &Path, _: &str, _: &str| {
            fs::write(dest, &src).map_err(|e| e.to_string())
        };
        let e = resolve(&f, &[], cache.path(), false, None, &good).unwrap_err();
        assert!(e.contains("ffmpeg"), "{e}");
        let e = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &good).unwrap_err();
        assert!(e.contains("lasts 1000 ms, the plan says 3000 ms"), "{e}");
    }

    #[test]
    fn the_wav_hash_is_compared_with_the_plans_reference_and_a_difference_is_recorded() {
        let cache = tempfile::tempdir().unwrap();
        let src = tone(6);
        let mut f = pinned_fixture(&src);
        let good = |_: &str, dest: &Path, _: &str, _: &str| {
            fs::write(dest, &src).map_err(|e| e.to_string())
        };
        let first = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &good).unwrap();
        let Where::Pinned(p) = &mut f.origin else {
            unreachable!()
        };
        p.reference_wav_sha256 = Some(first.sha256.clone());
        let same = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &good).unwrap();
        assert_eq!(same.source.unwrap().matches_reference, Some(true));
        let Where::Pinned(p) = &mut f.origin else {
            unreachable!()
        };
        p.reference_wav_sha256 = Some("0".repeat(64));
        let other = resolve(&f, &[], cache.path(), false, Some(&ffmpeg()), &good).unwrap();
        assert_eq!(other.source.unwrap().matches_reference, Some(false));
    }

    #[test]
    fn speech_checks_look_at_format_length_and_energy_never_at_words() {
        assert!(check_speech_wav(&tone(5), 5000).is_ok());
        assert!(check_speech_wav(&tone(5), 4000)
            .unwrap_err()
            .contains("5000 ms"));
        // Silence is not speech.
        let mut silent = tone(5);
        let n = silent.len();
        silent[44..n].fill(0);
        assert!(check_speech_wav(&silent, 5000)
            .unwrap_err()
            .contains("carry speech-level energy"));
        // Not 16 kHz mono.
        let mut stereo = tone(5);
        stereo[22..24].copy_from_slice(&2u16.to_le_bytes());
        assert!(check_speech_wav(&stereo, 5000)
            .unwrap_err()
            .contains("16 kHz mono"));
        let mut rate = tone(5);
        rate[24..28].copy_from_slice(&44100u32.to_le_bytes());
        assert!(check_speech_wav(&rate, 5000)
            .unwrap_err()
            .contains("44100 Hz"));
        assert!(check_speech_wav(b"RIFF", 1).is_err());
    }

    #[test]
    fn a_synthetic_stand_in_is_labelled_and_only_built_when_allowed() {
        let cache = tempfile::tempdir().unwrap();
        fs::create_dir_all(cache.path().join("fixtures")).unwrap();
        fs::write(cache.path().join("fixtures/jfk.wav"), wav(16000)).unwrap();
        let plan = committed_plan();
        let clean = resolve(
            &plan.fixtures[0],
            &[],
            cache.path(),
            false,
            None,
            &no_download,
        )
        .unwrap();
        assert_eq!(clean.provenance, Provenance::Fetched);
        assert_eq!(clean.duration_ms, 1000);

        // The pinned recording cannot be fetched: a published run refuses, an indicative one
        // stands in with a repeat of en_clean and says why.
        let refused = resolve(
            &plan.fixtures[1],
            std::slice::from_ref(&clean),
            cache.path(),
            false,
            Some(&ffmpeg()),
            &no_download,
        )
        .unwrap_err();
        assert!(refused.contains("offline"), "{refused}");
        let long = resolve(
            &plan.fixtures[1],
            std::slice::from_ref(&clean),
            cache.path(),
            true,
            Some(&ffmpeg()),
            &no_download,
        )
        .unwrap();
        assert_eq!(long.duration_ms, 180_000);
        assert!(matches!(&long.provenance,
            Provenance::Synthetic(s) if s.contains("en_clean repeated") && s.contains("offline")));
        assert!(long.source.is_none());
        // it_30s has no fallback: it is missing, not faked.
        assert!(resolve(
            &plan.fixtures[2],
            &[clean],
            cache.path(),
            true,
            Some(&ffmpeg()),
            &no_download
        )
        .is_err());
    }

    /// Needs the network, so it does nothing unless `SUSSURRANTE_WHISPER_NETWORK_TESTS=1` (no CI
    /// job sets it, and `--include-ignored` does not reach it): `SUSSURRANTE_WHISPER_NETWORK_TESTS=1
    /// cargo test -p xtask the_committed_plan`. Fetches the two recordings (about 16 MB) through
    /// the real downloader and asserts the plan's pins hold: source SHA-256, exact cut length and
    /// the checks. The reference WAV hash is only asserted when ffmpeg is 6.1.1, the build it
    /// was recorded with.
    #[test]
    fn the_committed_plan_pins_recordings_that_still_fetch_and_cut_as_recorded() {
        if std::env::var("SUSSURRANTE_WHISPER_NETWORK_TESTS").as_deref() != Ok("1") {
            eprintln!(
                "skipped: set SUSSURRANTE_WHISPER_NETWORK_TESTS=1 to download the recordings"
            );
            return;
        }
        let v6_1_1 = Command::new(ffmpeg())
            .arg("-version")
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("version 6.1.1"));
        let cache = tempfile::tempdir().unwrap();
        let plan = committed_plan();
        for f in [&plan.fixtures[1], &plan.fixtures[2]] {
            let r = resolve(
                f,
                &[],
                cache.path(),
                false,
                Some(&ffmpeg()),
                &crate::fetch::download,
            )
            .unwrap();
            let Where::Pinned(pin) = &f.origin else {
                unreachable!()
            };
            assert_eq!(r.duration_ms, pin.duration_ms as u64);
            let s = r.source.unwrap();
            if v6_1_1 {
                assert_eq!(s.matches_reference, Some(true), "{}", f.name);
            }
        }
    }

    #[test]
    fn only_what_is_measured_and_what_it_derives_from_is_resolved() {
        let plan = committed_plan();
        let names = |w: &[&str]| {
            needed(
                &plan.fixtures,
                &w.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            names(&["en_clean"]),
            ["en_clean"],
            "--quick fetches nothing"
        );
        assert_eq!(names(&["it_30s"]), ["it_30s"]);
        assert_eq!(
            names(&["en_long_3m_mp3"]),
            ["en_long_3m", "en_long_3m_mp3"],
            "the MP3 copy needs its source"
        );
    }

    #[test]
    fn a_pinned_fixtures_facts_carry_its_source_and_licence() {
        let r = Resolved {
            name: "x".into(),
            path: "x.wav".into(),
            sha256: "a".into(),
            duration_ms: 1,
            provenance: Provenance::Pinned,
            language: None,
            source: Some(Source {
                url: "https://u/x.mp3".into(),
                sha256: "b".into(),
                page: "https://p/".into(),
                licence: "PD".into(),
                matches_reference: Some(true),
            }),
        };
        let v = facts(&r);
        assert_eq!(v["provenance"], "pinned");
        assert_eq!(
            (
                &v["source_url"],
                &v["source_sha256"],
                &v["licence"],
                &v["matches_reference_wav"]
            ),
            (
                &"https://u/x.mp3".into(),
                &"b".into(),
                &"PD".into(),
                &true.into()
            )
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
        let e = resolve(
            &plan.fixtures[3],
            &[],
            cache.path(),
            true,
            None,
            &no_download,
        )
        .unwrap_err();
        assert!(e.contains("en_long_3m"), "{e}");
    }
}
