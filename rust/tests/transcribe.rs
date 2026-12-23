//! A file in, a Transcript out, through the library adapter. These need the engine's `base`
//! model and the `jfk.wav` fixture in the tooling's cache (`cargo xtask core fetch`), so they are
//! `#[ignore]`d like the core's model-backed tests; CI runs them with `--include-ignored`.
use std::path::PathBuf;
use std::time::Duration;
use sussurrante_whisper::{Audio, ErrorCategory, Ffmpeg, Options, Whisper};

fn cache() -> PathBuf {
    match std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => c.into(),
        None => PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/sussurrante-whisper"),
    }
}
fn base() -> PathBuf {
    cache().join("models/ggml-base.bin")
}
fn jfk() -> PathBuf {
    cache().join("fixtures/jfk.wav")
}
fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../spec/conformance/fixtures")
        .join(name)
}
fn path_of(p: &std::path::Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn a_model_id_is_resolved_through_the_model_cache_and_never_downloaded() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("transcribe-empty-cache");
    let e = Whisper::builder()
        .cache_root(root)
        .build()
        .load("base")
        .err()
        .unwrap();
    assert_eq!(e.category(), ErrorCategory::ModelMissing);
    assert!(e.message().contains("download"), "{e}");
}

#[test]
fn a_custom_model_path_that_is_not_there_is_model_missing() {
    let e = Whisper::new().load("./does-not-exist.bin").err().unwrap();
    assert_eq!(e.category(), ErrorCategory::ModelMissing);
}

#[test]
#[ignore = "needs the base model and jfk.wav: cargo xtask core fetch"]
fn transcribes_a_file_into_a_transcript() {
    let mut model = Whisper::new().load(path_of(&base())).unwrap();
    let t = model
        .transcribe(Audio::file(jfk()), &Options::new().threads(4))
        .unwrap();
    assert_eq!(t.language.as_deref(), Some("en"));
    assert!(t.language_probability.is_some());
    assert!(
        t.text
            .to_lowercase()
            .contains("ask not what your country can do for you"),
        "{}",
        t.text
    );
    assert!(!t.segments.is_empty());
    assert!(
        t.segments
            .iter()
            .all(|s| s.start_ms <= s.end_ms && s.end_ms <= t.duration_ms)
    );
    assert_eq!(t.diagnostics.adapter, "library");
    assert_eq!(t.diagnostics.decoder, "wav");
    assert_eq!(t.diagnostics.load_ms, None);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn per_call_options_reach_the_core_and_a_loaded_model_is_reused() {
    let mut model = Whisper::new().load(path_of(&base())).unwrap();
    let silence = Audio::file(fixture("silence_5s.wav"));
    let t = model
        .transcribe(silence.clone(), &Options::new().language("en").threads(2))
        .unwrap();
    assert_eq!(t.language.as_deref(), Some("en"));
    assert_eq!(t.language_probability, None);
    assert_eq!(t.diagnostics.threads, 2);
    // The same Model again: one Loaded model, one run at a time.
    assert!(
        model
            .transcribe(silence, &Options::new().language("en"))
            .is_ok()
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_bad_option_is_invalid_options_and_a_nonzero_timeout_is_not() {
    let mut model = Whisper::new().load(path_of(&base())).unwrap();
    let short = || Audio::file(fixture("short_50ms.wav"));
    for o in [
        Options::new().threads(0),
        Options::new().threads(513),
        Options::new().language("english"),
        Options::new().prompt("a\0b"),
        Options::new().timeout(Duration::ZERO),
    ] {
        let e = model.transcribe(short(), &o).unwrap_err();
        assert_eq!(e.category(), ErrorCategory::InvalidOptions, "{o:?}");
    }
    // Less than a millisecond is rounded up to one, never down to the invalid zero.
    let e = model
        .transcribe(
            Audio::file(fixture("silence_5s.wav")),
            &Options::new().timeout(Duration::from_micros(1)),
        )
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::Timeout);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_builders_defaults_apply_and_a_call_overrides_them() {
    let whisper = Whisper::builder()
        .threads(1)
        .ffmpeg(Ffmpeg::Disabled)
        .build();
    let mut model = whisper.load(path_of(&base())).unwrap();
    let audio = || Audio::file(fixture("silence_5s.wav"));
    let t = model
        .transcribe(audio(), &Options::new().language("en"))
        .unwrap();
    assert_eq!(t.diagnostics.threads, 1);
    let t = model
        .transcribe(audio(), &Options::new().language("en").threads(2))
        .unwrap();
    assert_eq!(t.diagnostics.threads, 2);
    // Ffmpeg::Disabled: an M4A reaches no decoder.
    let e = model
        .transcribe(Audio::file(fixture("tone_44k_stereo.m4a")), &Options::new())
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::AudioUnsupported);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_buffer_input_is_recognised_by_content_and_models_do_not_warn_about_each_other() {
    let bytes = std::fs::read(fixture("tone_44k_stereo.mp3")).unwrap();
    let whisper = Whisper::new();
    let mut a = whisper.load(path_of(&base())).unwrap();
    let _b = whisper.load(path_of(&base())).unwrap();
    let t = a
        .transcribe(Audio::bytes(bytes), &Options::new().language("en"))
        .unwrap();
    assert_eq!(t.diagnostics.decoder, "mp3");
    // Several Loaded models are allowed in Rust: no multiple_loaded_models warning (#25 Q3).
    assert!(
        t.diagnostics
            .warnings
            .iter()
            .all(|w| w.code != "multiple_loaded_models")
    );
}
