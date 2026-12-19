//! Audio input at the library's seam: bytes or a file in, 16 kHz mono f32 out (ticket #35).
//! No model is involved, so none of this needs the engine's data.
use std::path::{Path, PathBuf};
use std::time::Instant;
use sussurrante_whisper_core::audio::{self, ExternalDecoder};
use sussurrante_whisper_core::run::Poller;

/// A poll that never stops the run.
fn calm() -> Poller<'static> {
    Poller::new(Instant::now(), None, None)
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../spec/conformance/fixtures")
        .join(name)
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn decode(name: &str) -> audio::Decoded {
    audio::decode_bytes(&bytes(name), &ExternalDecoder::Off, &calm())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn rms(a: &[f32]) -> f64 {
    (a.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / a.len() as f64).sqrt()
}

/// RMS of the difference over the common length.
fn rms_diff(a: &[f32], b: &[f32]) -> f64 {
    let n = a.len().min(b.len());
    let d: Vec<f32> = (0..n).map(|i| a[i] - b[i]).collect();
    rms(&d)
}

#[test]
fn a_16_khz_wav_passes_through_unresampled() {
    let d = decode("silence_5s.wav");
    assert_eq!(d.decoder, "wav");
    assert_eq!(d.samples.len(), 5 * 16_000);
}

#[test]
fn every_built_in_format_decodes_to_the_same_length_and_names_its_decoder() {
    // 3 s at 44.1 kHz stereo, in each format: 48 000 samples at 16 kHz, gapless MP3 included.
    for (name, decoder) in [
        ("tone_44k_stereo.wav", "wav"),
        ("tone_44k_stereo.flac", "flac"),
        ("tone_44k_stereo.mp3", "mp3"),
        ("tone_44k_stereo.ogg", "ogg"),
    ] {
        let d = decode(name);
        assert_eq!(d.decoder, decoder, "{name}");
        assert_eq!(d.samples.len(), 48_000, "{name}");
    }
}

#[test]
fn a_48_khz_mono_wav_is_resampled_three_to_one() {
    assert_eq!(decode("tone_48k_mono.wav").samples.len(), 48_000);
}

#[test]
fn formats_are_recognised_by_content_not_extension() {
    let reference = decode("tone_44k_stereo.mp3");
    let renamed = decode("mp3_named_wav.wav");
    assert_eq!(renamed.decoder, "mp3");
    assert_eq!(renamed.samples, reference.samples);
    assert_eq!(decode("flac_no_extension").decoder, "flac");
    // The file path goes through the same sniffing.
    let from_file = audio::decode_file(
        &fixture("mp3_named_wav.wav"),
        &ExternalDecoder::Off,
        &calm(),
    )
    .unwrap();
    assert_eq!(from_file.samples, reference.samples);
}

#[test]
fn lossless_flac_decodes_to_exactly_the_wav_it_came_from() {
    assert_eq!(
        decode("tone_44k_stereo.flac").samples,
        decode("tone_44k_stereo.wav").samples
    );
}

#[test]
fn lossy_formats_stay_close_to_the_source_signal() {
    let wav = decode("tone_44k_stereo.wav");
    let signal = rms(&wav.samples);
    assert!(signal > 0.05, "the tone must be audible: {signal}");
    for name in ["tone_44k_stereo.mp3", "tone_44k_stereo.ogg"] {
        let d = decode(name);
        // Gapless MP3 keeps the alignment; Vorbis has no encoder delay to trim.
        let err = rms_diff(&wav.samples, &d.samples);
        assert!(
            err < 0.25 * signal,
            "{name}: error {err} against signal {signal}"
        );
    }
}

#[test]
fn the_resampler_keeps_the_signal_level_and_the_mixdown_is_the_mean() {
    // The WAV's two channels have different pitches: the mean has about half the power of
    // either, and resampling must not change the level.
    let wav = decode("tone_44k_stereo.wav");
    let (source, rate) = audio::decode_source_rate(&bytes("tone_44k_stereo.wav")).unwrap();
    assert_eq!(rate, 44_100);
    assert_eq!(source.len(), 3 * 44_100);
    let (a, b) = (rms(&source), rms(&wav.samples));
    assert!((a - b).abs() < 0.03 * a, "level {a} became {b}");
}

/// The whole-buffer reference: decode and mix down everything at the source rate, then
/// resample the one big buffer in a single call.
fn whole_buffer(bytes: &[u8]) -> Vec<f32> {
    use rubato::{audioadapter_buffers::direct::InterleavedSlice, Fft, FixedSync, Resampler};
    let (source, rate) = audio::decode_source_rate(bytes).unwrap();
    if rate == 16_000 {
        return source;
    }
    let mut r = Fft::<f32>::new(
        rate as usize,
        16_000,
        audio::RESAMPLER_CHUNK_FRAMES,
        1,
        FixedSync::Input,
    )
    .unwrap();
    let input = InterleavedSlice::new(&source, 1, source.len()).unwrap();
    let out = r.process_all(&input, source.len(), None).unwrap();
    let mut v = out.take_data();
    // The length rule of wire-format.md: ceil(n * 16000 / rate), by integer arithmetic.
    v.truncate((source.len() as u64 * 16_000).div_ceil(u64::from(rate)) as usize);
    v
}

#[test]
fn streamed_decode_equals_whole_buffer_decode_byte_for_byte() {
    // MP3 packets are 1152 frames and the ratio 441:160 is not an integer, so packet
    // boundaries, resampler chunks and the ratio all disagree: the strictest inputs.
    for name in [
        "tone_44k_stereo.mp3",
        "tone_44k_stereo.flac",
        "tone_44k_stereo.ogg",
        "tone_44k_stereo.wav",
        "tone_48k_mono.wav",
    ] {
        let bytes = bytes(name);
        let streamed = audio::decode_bytes(&bytes, &ExternalDecoder::Off, &calm())
            .unwrap()
            .samples;
        let whole = whole_buffer(&bytes);
        assert_eq!(streamed.len(), whole.len(), "{name}");
        let same = streamed
            .iter()
            .zip(&whole)
            .all(|(a, b)| a.to_bits() == b.to_bits());
        assert!(same, "{name}: streamed and whole-buffer samples differ");
    }
}

fn code(r: Result<audio::Decoded, sussurrante_whisper_core::Error>) -> &'static str {
    r.err().expect("an error").code
}

#[test]
fn bytes_that_are_no_audio_are_unsupported() {
    // The junk is a fixed pseudo-random run that contains MPEG-sync-looking pairs deep inside:
    // only a magic at offset 0 counts.
    assert_eq!(
        code(audio::decode_bytes(
            &bytes("junk.bin"),
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_unsupported"
    );
    assert_eq!(
        code(audio::decode_bytes(b"", &ExternalDecoder::Off, &calm())),
        "audio_unsupported"
    );
    assert_eq!(
        code(audio::decode_bytes(
            b"RIFF....AVI ",
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_unsupported"
    );
}

#[test]
fn formats_the_build_does_not_carry_are_unsupported_not_corrupt() {
    // M4A/AAC and Opus belong to the External decoder; with it off they are unsupported.
    for name in ["tone_44k_stereo.m4a", "tone_44k_stereo.opus"] {
        assert_eq!(
            code(audio::decode_bytes(
                &bytes(name),
                &ExternalDecoder::Off,
                &calm()
            )),
            "audio_unsupported",
            "{name}"
        );
    }
}

#[test]
fn a_file_that_ends_before_the_length_it_declares_is_corrupt() {
    assert_eq!(
        code(audio::decode_bytes(
            &bytes("truncated.mp3"),
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_corrupt"
    );
    let wav = bytes("tone_44k_stereo.wav");
    assert_eq!(
        code(audio::decode_bytes(
            &wav[..wav.len() / 2],
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_corrupt"
    );
    let flac = bytes("tone_44k_stereo.flac");
    assert_eq!(
        code(audio::decode_bytes(
            &flac[..flac.len() / 2],
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_corrupt"
    );
}

#[test]
fn zero_length_audio_decodes_to_nothing() {
    let d = decode("zero_length.wav");
    assert!(d.samples.is_empty());
}

#[test]
fn a_missing_file_and_a_directory_are_unreadable() {
    let off = ExternalDecoder::Off;
    assert_eq!(
        code(audio::decode_file(
            &fixture("no-such-file.wav"),
            &off,
            &calm()
        )),
        "audio_unreadable"
    );
    assert_eq!(
        code(audio::decode_file(&fixture("."), &off, &calm())),
        "audio_unreadable"
    );
}

#[test]
fn samples_input_is_taken_as_it_is() {
    let s = [0.0f32, 0.5, -0.5];
    let d = audio::from_samples(&s).unwrap();
    assert_eq!((d.samples.as_slice(), d.decoder), (&s[..], "samples"));
    assert_eq!(code(audio::from_samples(&[0.0, f32::NAN])), "audio_corrupt");
}

// ---- The External decoder: a user-installed ffmpeg, invoked and never linked. ----

/// The ffmpeg on `PATH`, or `None` where there is none. CI installs it, so there a missing
/// one is a failure, not a skip.
fn ffmpeg() -> Option<PathBuf> {
    let found = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("ffmpeg"))
            .find(|f| f.is_file())
    });
    if found.is_none() && std::env::var_os("CI").is_some() {
        panic!("ffmpeg is not installed: CI installs it (apt-get install ffmpeg)");
    }
    if found.is_none() {
        eprintln!("skipped: no ffmpeg on PATH");
    }
    found
}

#[test]
fn external_decoder_reads_what_the_built_in_formats_cannot() {
    let Some(ffmpeg) = ffmpeg() else { return };
    let reference = decode("tone_44k_stereo.wav");
    let level = rms(&reference.samples);
    for setting in [ExternalDecoder::Auto, ExternalDecoder::Path(ffmpeg)] {
        for name in ["tone_44k_stereo.m4a", "tone_44k_stereo.opus"] {
            let d = audio::decode_bytes(&bytes(name), &setting, &calm())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(d.decoder, "external", "{name}");
            let n = d.samples.len() as i64;
            assert!((n - 48_000).abs() < 1_000, "{name}: {n} samples");
            // ffmpeg mixes down and resamples by its own rules (its stereo-to-mono sum is
            // about 3 dB hotter than the mean), which is why these inputs are compared under
            // a tolerance class and never byte for byte.
            let ratio = rms(&d.samples) / level;
            assert!((0.5..2.0).contains(&ratio), "{name}: level ratio {ratio}");
            // A file path gives the same samples as the buffer: both reach ffmpeg as a file.
            let from_file = audio::decode_file(&fixture(name), &setting, &calm()).unwrap();
            assert_eq!(from_file.samples, d.samples, "{name}");
        }
    }
}

#[test]
fn bytes_ffmpeg_cannot_decode_are_decoder_failed() {
    let Some(_) = ffmpeg() else { return };
    assert_eq!(
        code(audio::decode_bytes(
            &bytes("junk.bin"),
            &ExternalDecoder::Auto,
            &calm()
        )),
        "decoder_failed"
    );
}

#[test]
fn an_external_decoder_that_cannot_run_is_decoder_failed() {
    let missing = ExternalDecoder::Path(PathBuf::from("/nonexistent/ffmpeg"));
    assert_eq!(
        code(audio::decode_bytes(&bytes("junk.bin"), &missing, &calm())),
        "decoder_failed"
    );
    // A built-in format never needs it, so the broken location is not even looked at.
    assert!(audio::decode_bytes(&bytes("tone_44k_stereo.flac"), &missing, &calm()).is_ok());
}

#[test]
fn a_recognised_but_failing_file_is_never_retried_through_the_external_decoder() {
    let Some(_) = ffmpeg() else { return };
    let r = audio::decode_bytes(&bytes("truncated.mp3"), &ExternalDecoder::Auto, &calm());
    assert_eq!(code(r), "audio_corrupt");
}

#[test]
fn off_means_unsupported_even_where_ffmpeg_is_installed() {
    assert_eq!(
        code(audio::decode_bytes(
            &bytes("tone_44k_stereo.m4a"),
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_unsupported"
    );
}

/// A 16 kHz mono s16 WAV of `n` ramp samples whose header declares `declared` data bytes.
fn wav_declaring(declared: u32, n: usize) -> Vec<u8> {
    let mut b = b"RIFF\xff\xff\xff\xffWAVEfmt ".to_vec();
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]);
    b.extend(16_000u32.to_le_bytes());
    b.extend(32_000u32.to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend(declared.to_le_bytes());
    for i in 0..n {
        b.extend(((i % 200) as i16 * 100).to_le_bytes());
    }
    b
}

#[test]
fn a_streamed_wav_with_an_unknown_data_length_is_not_corrupt() {
    // Encoders that write to a pipe cannot know the length: 0 and 0xFFFFFFFF mean "unknown".
    for declared in [0u32, 0xFFFF_FFFF] {
        let d = audio::decode_bytes(
            &wav_declaring(declared, 16_000),
            &ExternalDecoder::Off,
            &calm(),
        )
        .unwrap_or_else(|e| panic!("declared {declared}: {e}"));
        assert_eq!(d.samples.len(), 16_000, "declared {declared}");
    }
    // A length that is plainly declared and not met is still truncation.
    assert_eq!(
        code(audio::decode_bytes(
            &wav_declaring(64_000, 16_000),
            &ExternalDecoder::Off,
            &calm()
        )),
        "audio_corrupt"
    );
}

// ---- the decode loop polls the run (#16 Q7) ----

/// A poller whose hook answers true from its `after`-th call on; returns the call counter.
fn stops_after(after: u32) -> (std::rc::Rc<std::cell::Cell<u32>>, impl Fn() -> bool) {
    let n = std::rc::Rc::new(std::cell::Cell::new(0));
    let c = n.clone();
    (n, move || {
        c.set(c.get() + 1);
        c.get() > after
    })
}

#[test]
fn an_abort_ends_a_built_in_decode_mid_stream() {
    let (count, hook) = stops_after(10);
    let poller = Poller::new(Instant::now(), None, Some(&hook));
    let r = audio::decode_bytes(
        &bytes("tone_44k_stereo.mp3"),
        &ExternalDecoder::Off,
        &poller,
    );
    assert_eq!(code(r), "aborted");
    // The fixture has about 115 packets: the decode stopped at the poll after the tenth.
    assert_eq!(count.get(), 11);
}

#[test]
fn a_timeout_ends_a_decode_as_a_timeout() {
    let past = Instant::now() - std::time::Duration::from_secs(1);
    let poller = Poller::new(past, Some(1), None);
    let r = audio::decode_bytes(
        &bytes("tone_44k_stereo.flac"),
        &ExternalDecoder::Off,
        &poller,
    );
    assert_eq!(code(r), "timeout");
}

#[test]
fn an_abort_ends_an_external_decode_and_kills_the_decoder() {
    let Some(_) = ffmpeg() else { return };
    let (count, hook) = stops_after(3);
    let poller = Poller::new(Instant::now(), None, Some(&hook));
    let started = Instant::now();
    let r = audio::decode_bytes(
        &bytes("tone_44k_stereo.m4a"),
        &ExternalDecoder::Auto,
        &poller,
    );
    assert_eq!(code(r), "aborted");
    assert_eq!(count.get(), 4);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}
