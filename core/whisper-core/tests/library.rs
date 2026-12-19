//! The library adapter: `Model::load`, `transcribe_file`, `info`.
//! Model-backed tests are `#[ignore]`d; CI runs them with `--include-ignored`.
mod support;
use serde_json::Value;
use std::path::Path;
use std::time::Instant;
use support::*;
use sussurrante_whisper_core::{info_json, Adapter, Call, Model};

fn call() -> Call {
    Call {
        adapter: Adapter::Library,
        started: Instant::now(),
    }
}

fn envelope(model: &Model, wav: &Path, options: &str) -> Value {
    serde_json::from_str(&model.transcribe_file(wav, options, call())).unwrap()
}

#[test]
fn info_reports_core_version_engine_commit_target_and_kernel_path() {
    let info: Value = serde_json::from_str(&info_json()).unwrap();
    assert_eq!(info["core_version"], "0.0.0");
    assert_eq!(info["engine_commit"], PINNED_ENGINE_COMMIT);
    assert_eq!(info["target"], "linux-x86_64-v3");
    let kernels = info["kernel_path"].as_str().unwrap();
    for f in ["AVX = 1", "AVX2 = 1", "F16C = 1", "FMA = 1", "BMI2 = 1"] {
        assert!(kernels.contains(f), "{kernels}");
    }
    assert!(!kernels.contains("AVX512 = 1"), "{kernels}");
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
        v["diag"]["load_ms"].is_u64(),
        "the first transcription reports the load"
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
    assert_eq!(code("/etc/hostname", "{}"), "audio_unsupported");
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
