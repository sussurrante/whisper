//! The three audio inputs through a loaded model (#35): file, buffer and samples.
//! Model-backed tests are `#[ignore]`d; CI runs them with `--include-ignored`.
mod support;
use serde_json::{value::RawValue, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;
use support::*;
use sussurrante_whisper_core::{Adapter, AudioInput, Call, Model};

fn call() -> Call {
    Call {
        adapter: Adapter::Library,
        started: Instant::now(),
        load_ms: None,
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../spec/conformance/fixtures")
        .join(name)
}

/// The envelope's `result` bytes, exactly as written.
fn result_bytes(envelope: &str) -> String {
    #[derive(serde::Deserialize)]
    struct E<'a> {
        #[serde(borrow)]
        result: Option<&'a RawValue>,
    }
    let e: E = serde_json::from_str(envelope).unwrap();
    e.result
        .unwrap_or_else(|| panic!("no result in {envelope}"))
        .get()
        .to_string()
}

/// 16 kHz mono s16 WAV data chunk as f32: the samples-input rule of conformance.md.
fn wav_samples(path: &Path) -> Vec<f32> {
    let b = std::fs::read(path).unwrap();
    // Walk the RIFF chunks to `data`: real files carry other chunks before it.
    let mut at = 12;
    while &b[at..at + 4] != b"data" {
        at += 8 + u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
    }
    let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
    b[at + 8..at + 8 + len]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0)
        .collect()
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn samples_buffer_and_file_give_byte_identical_transcripts() {
    let model = Model::load(&base_model()).unwrap();
    let wav = jfk_wav();
    let opts = r#"{"threads":4}"#;
    let file = model.transcribe_with(AudioInput::File(&wav), opts, "{}", None, call());
    let bytes = std::fs::read(&wav).unwrap();
    let buffer = model.transcribe_with(AudioInput::Buffer(&bytes), opts, "{}", None, call());
    let samples = wav_samples(&wav);
    let from_samples =
        model.transcribe_with(AudioInput::Samples(&samples), opts, "{}", None, call());
    assert_eq!(result_bytes(&file), result_bytes(&buffer));
    assert_eq!(result_bytes(&file), result_bytes(&from_samples));
    let diag = |e: &str| serde_json::from_str::<Value>(e).unwrap()["diag"]["decoder"].clone();
    assert_eq!(
        (diag(&file), diag(&buffer), diag(&from_samples)),
        ("wav".into(), "wav".into(), "samples".into())
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_44_khz_stereo_mp3_reports_its_gapless_duration_and_decoder() {
    let model = Model::load(&base_model()).unwrap();
    let mp3 = fixture("tone_44k_stereo.mp3");
    let env: Value = serde_json::from_str(&model.transcribe_with(
        AudioInput::File(&mp3),
        r#"{"threads":4}"#,
        "{}",
        None,
        call(),
    ))
    .unwrap();
    assert_eq!(env["ok"], true, "{env}");
    assert_eq!(env["result"]["duration_ms"], 3000);
    assert_eq!(env["diag"]["decoder"], "mp3");
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn audio_errors_carry_their_categories_and_run_parameters_are_validated_first() {
    let model = Model::load(&base_model()).unwrap();
    let code = |input: AudioInput, run: &str| -> String {
        let e: Value =
            serde_json::from_str(&model.transcribe_with(input, "{}", run, None, call())).unwrap();
        e["error"]["code"].as_str().unwrap_or("ok").to_string()
    };
    let junk = std::fs::read(fixture("junk.bin")).unwrap();
    let off = r#"{"external_decoder":false}"#;
    assert_eq!(code(AudioInput::Buffer(&junk), off), "audio_unsupported");
    assert_eq!(
        code(
            AudioInput::Buffer(&junk),
            r#"{"external_decoder":"/nonexistent/ffmpeg"}"#
        ),
        "decoder_failed"
    );
    let truncated = std::fs::read(fixture("truncated.mp3")).unwrap();
    assert_eq!(code(AudioInput::Buffer(&truncated), "{}"), "audio_corrupt");
    assert_eq!(
        code(AudioInput::Samples(&[f32::NAN; 4]), "{}"),
        "audio_corrupt"
    );
    assert_eq!(
        code(AudioInput::File(&fixture("missing.wav")), "{}"),
        "audio_unreadable"
    );
    // Run parameters are checked before the audio is touched.
    assert_eq!(
        code(
            AudioInput::File(&fixture("missing.wav")),
            r#"{"external_decoder":true}"#
        ),
        "invalid_options"
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_external_decoder_transcribes_an_m4a_when_ffmpeg_is_installed() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        assert!(std::env::var_os("CI").is_none(), "CI installs ffmpeg");
        eprintln!("skipped: no ffmpeg");
        return;
    }
    let model = Model::load(&base_model()).unwrap();
    let m4a = fixture("tone_44k_stereo.m4a");
    let env: Value = serde_json::from_str(&model.transcribe_with(
        AudioInput::File(&m4a),
        r#"{"threads":4}"#,
        "{}",
        None,
        call(),
    ))
    .unwrap();
    assert_eq!(env["ok"], true, "{env}");
    assert_eq!(env["diag"]["decoder"], "external");
}
