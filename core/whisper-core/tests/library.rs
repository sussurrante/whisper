//! The library adapter: `Model::load`, `transcribe_file`, `info`.
//! Model-backed tests are `#[ignore]`d; CI runs them with `--include-ignored`.
mod support;
use serde_json::Value;
use std::path::Path;
use std::time::Instant;
use support::*;
use sussurrante_whisper_core::engine::{check_sample_count, Context};
use sussurrante_whisper_core::{info_json, Adapter, AudioInput, Call, Model};

fn call() -> Call {
    Call {
        adapter: Adapter::Library,
        started: Instant::now(),
        load_ms: None,
    }
}

fn envelope(model: &Model, wav: &Path, options: &str) -> Value {
    serde_json::from_str(&model.transcribe_file(wav, options, call())).unwrap()
}

#[test]
fn info_reports_core_version_engine_commit_target_and_kernel_path() {
    let info: Value = serde_json::from_str(&info_json()).unwrap();
    assert_eq!(info["core_version"], "1.0.0");
    assert_eq!(info["engine_commit"], PINNED_ENGINE_COMMIT);
    let kernels = info["kernel_path"].as_str().unwrap();
    // ggml's own report must show exactly the baseline's kernels, and none above it.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    let (target, on, off) = (
        "linux-x86_64-v3",
        &["AVX = 1", "AVX2 = 1", "F16C = 1", "FMA = 1", "BMI2 = 1"][..],
        &["AVX512 = 1"][..],
    );
    #[cfg(target_arch = "aarch64")]
    let (target, on, off) = (
        if cfg!(target_os = "macos") {
            "macos-arm64"
        } else {
            "linux-arm64-v8.2"
        },
        &["NEON = 1", "FP16_VA = 1", "DOTPROD = 1"][..],
        &["SVE = 1", "MATMUL_INT8 = 1"][..],
    );
    assert_eq!(info["target"], target);
    for f in on {
        assert!(kernels.contains(f), "{kernels}");
    }
    for f in off {
        assert!(!kernels.contains(f), "{kernels}");
    }
}

#[test]
fn loading_a_missing_model_is_model_missing() {
    let e = Model::load(Path::new("/nonexistent/ggml-base.bin"))
        .err()
        .unwrap();
    assert_eq!(e.code, "model_missing");
}

#[test]
fn loading_a_file_that_is_not_a_ggml_model_is_model_format_unsupported() {
    let f = std::env::temp_dir().join(format!("not-a-model-{}.bin", std::process::id()));
    std::fs::write(&f, b"this is not a model").unwrap();
    let e = Model::load(&f).err().unwrap();
    assert_eq!(e.code, "model_format_unsupported");
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn transcribes_the_fixture_into_a_schema_valid_envelope() {
    let model = Model::load(&base_model()).unwrap();
    let env = model.transcribe_file(&jfk_wav(), r#"{"threads":4}"#, call());
    validate("envelope", &env);
    let v: Value = serde_json::from_str(&env).unwrap();
    let t = &v["result"];
    assert_eq!(t["language"], "en");
    assert!(t["language_probability"].as_f64().unwrap() > 0.9);
    assert_eq!(t["duration_ms"], 11000);
    assert!(
        t["text"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("ask not what your country can do for you"),
        "{t}"
    );
    assert_eq!(v["diag"]["adapter"], "library");
    assert_eq!(v["diag"]["decoder"], "wav");
    assert_eq!(v["diag"]["threads"], 4);
    assert_eq!(v["diag"]["engine_commit"], PINNED_ENGINE_COMMIT);
    assert!(
        v["diag"]["load_ms"].is_null(),
        "the model was loaded before the call, so the call reports no load"
    );
    // Envelope key order, and Transcript key order (the comparator checks it).
    let order: Vec<usize> = [
        "\"text\":",
        "\"language\":",
        "\"language_probability\":",
        "\"duration_ms\":",
        "\"segments\":",
    ]
    .iter()
    .map(|k| env.find(k).unwrap())
    .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{env}");
    assert!(env.starts_with(r#"{"ok":true,"result":{"text":"#), "{env}");
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn a_second_transcription_on_the_loaded_model_has_the_same_result_and_no_load_time() {
    let model = Model::load(&base_model()).unwrap();
    let first = model.transcribe_file(&jfk_wav(), r#"{"threads":4}"#, call());
    let second = model.transcribe_file(&jfk_wav(), r#"{"threads":4}"#, call());
    assert_eq!(split(&first).result, split(&second).result);
    assert!(split(&second).diag["load_ms"].is_null());
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn a_forced_language_has_no_probability() {
    let model = Model::load(&base_model()).unwrap();
    let v = envelope(&model, &jfk_wav(), r#"{"language":"en","threads":4}"#);
    assert_eq!(v["result"]["language"], "en");
    assert!(v["result"]["language_probability"].is_null());
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn failures_are_typed_envelopes_and_option_errors_come_first() {
    let model = Model::load(&base_model()).unwrap();
    let code = |wav: &str, options: &str| {
        let env = model.transcribe_file(Path::new(wav), options, call());
        validate("envelope", &env);
        let v: Value = serde_json::from_str(&env).unwrap();
        assert_eq!(v["ok"], false);
        v["error"]["code"].as_str().unwrap().to_string()
    };
    assert_eq!(code("/nonexistent.wav", "{}"), "audio_unreadable");
    // With the External decoder off, bytes that are no audio are unsupported; with it on (the
    // default, where ffmpeg is installed) they are the decoder's failure (#35).
    let env = model.transcribe_with(
        // Any file that is no audio, and exists on every target.
        AudioInput::File(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/Cargo.toml"
        ))),
        "{}",
        r#"{"external_decoder":false}"#,
        None,
        call(),
    );
    let v: Value = serde_json::from_str(&env).unwrap();
    assert_eq!(v["error"]["code"], "audio_unsupported");
    assert_eq!(
        code("/nonexistent.wav", r#"{"threads":0}"#),
        "invalid_options"
    );
    // The base model is multilingual; a .en model with a forced non-English language is
    // covered where such a model is available.
    assert_eq!(
        code("/nonexistent.wav", r#"{"language":"english"}"#),
        "invalid_options"
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn zero_length_audio_is_an_empty_transcript_with_null_language() {
    let model = Model::load(&base_model()).unwrap();
    let wav = std::env::temp_dir().join(format!("empty-{}.wav", std::process::id()));
    std::fs::write(&wav, wav_bytes(&[])).unwrap();
    let env = model.transcribe_file(&wav, "{}", call());
    validate("envelope", &env);
    let v: Value = serde_json::from_str(&env).unwrap();
    assert_eq!(
        v["result"],
        serde_json::json!({"text":"","language":null,"language_probability":null,"duration_ms":0,"segments":[]})
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn silence_is_an_empty_transcript_with_a_language() {
    let model = Model::load(&base_model()).unwrap();
    let wav = std::env::temp_dir().join(format!("silence-{}.wav", std::process::id()));
    std::fs::write(&wav, wav_bytes(&vec![0i16; 16000 * 5])).unwrap();
    let env = model.transcribe_file(&wav, r#"{"threads":4}"#, call());
    validate("envelope", &env);
    let v: Value = serde_json::from_str(&env).unwrap();
    assert_eq!(v["result"]["text"], "");
    assert_eq!(v["result"]["segments"], serde_json::json!([]));
    assert_eq!(v["result"]["duration_ms"], 5000);
}

/// A 16 kHz mono 16-bit PCM WAV.
fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&16000u32.to_le_bytes());
    b.extend_from_slice(&32000u32.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

#[test]
fn a_sample_count_the_engine_cannot_index_is_refused() {
    assert!(check_sample_count(i32::MAX as usize).is_ok());
    let e = check_sample_count(i32::MAX as usize + 1).unwrap_err();
    assert_eq!(e.code, "audio_unsupported");
}

fn temp_wav(name: &str, samples: &[i16]) -> std::path::PathBuf {
    let wav = std::env::temp_dir().join(format!("{name}-{}.wav", std::process::id()));
    std::fs::write(&wav, wav_bytes(samples)).unwrap();
    wav
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn audio_shorter_than_100_ms_yields_no_segments_and_no_detected_language() {
    let model = Model::load(&base_model()).unwrap();
    for n in [1usize, 2, 10, 1599] {
        let wav = temp_wav(&format!("short{n}"), &vec![1000i16; n]);
        let env = model.transcribe_file(&wav, r#"{"threads":2}"#, call());
        validate("envelope", &env);
        let v: Value = serde_json::from_str(&env).unwrap();
        assert_eq!(v["ok"], true, "{n} samples: {env}");
        assert_eq!(v["result"]["segments"], serde_json::json!([]), "{n}");
        assert_eq!(v["result"]["language"], Value::Null, "{n}");
        assert_eq!(v["result"]["language_probability"], Value::Null, "{n}");
        assert_eq!(v["result"]["duration_ms"], n / 16, "{n}");
        let forced = envelope(&model, &wav, r#"{"language":"de","threads":2}"#);
        assert_eq!(forced["result"]["language"], "de", "{n}");
    }
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_clip_at_the_100_ms_limit_still_transcribes_cleanly() {
    let model = Model::load(&base_model()).unwrap();
    let wav = temp_wav("limit", &vec![0i16; 1600]);
    let v = envelope(&model, &wav, r#"{"threads":2}"#);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["result"]["segments"], serde_json::json!([]));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_truncated_model_is_model_corrupt_not_a_silent_empty_transcript() {
    let full = std::fs::read(base_model()).unwrap();
    let dir = std::env::temp_dir().join(format!("trunc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The head only, and a model cut off in the middle of its tensors.
    for len in [100_000usize, full.len() / 2, full.len() - 1] {
        let f = dir.join(format!("ggml-base-{len}.bin"));
        std::fs::write(&f, &full[..len]).unwrap();
        let e = Model::load(&f)
            .err()
            .unwrap_or_else(|| panic!("{len} bytes loaded"));
        assert_eq!(e.code, "model_corrupt", "{len}: {e}");
    }
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_directory_as_audio_path_is_audio_unreadable() {
    let model = Model::load(&base_model()).unwrap();
    let v = envelope(&model, Path::new("/tmp"), "{}");
    assert_eq!(v["error"]["code"], "audio_unreadable");
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn pre_detection_gives_the_same_transcript_as_plain_auto() {
    // ADR 0007/0008: the separate language pass must not change the result. Observed
    // identical on 6 fixtures in the spike; this slice has one speech fixture.
    let model = Model::load(&base_model()).unwrap();
    let pre = model.transcribe_file(&jfk_wav(), r#"{"threads":4}"#, call());
    let plain = model.plain_auto_result_for_tests(&jfk_wav(), 4).unwrap();
    let pre = split(&pre).result;
    // Plain auto reports no probability; compare everything else byte for byte.
    let strip = |r: &str| {
        let mut v: Value = serde_json::from_str(r).unwrap();
        v["language_probability"] = Value::Null;
        v
    };
    assert_eq!(strip(&pre), strip(&plain));
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn an_engine_exception_is_an_error_not_an_abort() {
    // A negative thread count makes the engine throw. It must come back as an error.
    let mut ctx = Context::load(&base_model()).unwrap();
    let samples = vec![0.1f32; 16000];
    let e = ctx.full(&samples, -1, "en", None).err().expect("an error");
    assert_eq!(e.code, "inference_failed");
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn load_ms_is_what_the_caller_says_the_call_loaded() {
    // A load inside the call (the process adapter's) is the caller's to report; the core
    // never remembers an earlier load.
    let model = Model::load(&base_model()).unwrap();
    let c = Call {
        load_ms: Some(42),
        ..call()
    };
    let env = model.transcribe_file(&jfk_wav(), r#"{"threads":4}"#, c);
    assert_eq!(split(&env).diag["load_ms"], 42);
    let again = model.transcribe_file(&jfk_wav(), r#"{"threads":4}"#, call());
    assert!(split(&again).diag["load_ms"].is_null());
}
