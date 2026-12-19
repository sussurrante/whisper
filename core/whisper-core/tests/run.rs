//! Transcription semantics at runtime: thread counts, the timeout and the abort hook
//! (ADR 0002, ADR 0009, #16 Q6/Q12/Q13). Model-backed, so `#[ignore]`d without the cache.
mod support;
use serde_json::Value;
use std::cell::Cell;
use std::path::PathBuf;
use std::time::Instant;
use support::*;
use sussurrante_whisper_core::{available_cores, Adapter, AudioInput, Call, Model};

fn call() -> Call {
    Call {
        adapter: Adapter::Library,
        started: Instant::now(),
        load_ms: None,
    }
}

fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(16000u32.to_le_bytes());
    b.extend(32000u32.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for s in samples {
        b.extend(s.to_le_bytes());
    }
    b
}

/// 5 s of silence: enough to reach the engine, quick to run.
fn silence() -> PathBuf {
    // One file, written once: tests run in parallel threads.
    static FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    FILE.get_or_init(|| {
        let p = std::env::temp_dir().join(format!("run-silence-{}.wav", std::process::id()));
        std::fs::write(&p, wav_bytes(&vec![0i16; 16000 * 5])).unwrap();
        p
    })
    .clone()
}

fn code(envelope: &str) -> String {
    validate("envelope", envelope);
    let v: Value = serde_json::from_str(envelope).unwrap();
    assert_eq!(v["ok"], false, "{envelope}");
    v["error"]["code"].as_str().unwrap().to_string()
}

fn warnings(envelope: &str) -> Vec<String> {
    let v: Value = serde_json::from_str(envelope).unwrap();
    v["diag"]["warnings"]
        .as_array()
        .unwrap_or_else(|| panic!("{envelope}"))
        .iter()
        .map(|w| w["code"].as_str().unwrap().to_string())
        .collect()
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_thread_count_above_available_cores_is_honoured_with_a_warning() {
    let model = Model::load(&base_model()).unwrap();
    let n = available_cores() + 1;
    let env = model.transcribe_file(&silence(), &format!(r#"{{"threads":{n}}}"#), call());
    validate("envelope", &env);
    let v: Value = serde_json::from_str(&env).unwrap();
    assert_eq!(v["diag"]["threads"], n);
    assert_eq!(v["diag"]["available_cores"], available_cores());
    assert!(warnings(&env).contains(&"threads_exceed_available_cores".to_string()));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_default_thread_count_is_min_4_and_available_cores_without_a_warning() {
    let model = Model::load(&base_model()).unwrap();
    let env = model.transcribe_file(&silence(), "{}", call());
    let v: Value = serde_json::from_str(&env).unwrap();
    assert_eq!(v["diag"]["threads"], available_cores().min(4));
    // (Other tests load models in this process, so `multiple_loaded_models` may appear.)
    assert!(!warnings(&env).contains(&"threads_exceed_available_cores".to_string()));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_timeout_of_1_ms_ends_with_timeout_whether_or_not_the_language_is_forced() {
    let model = Model::load(&base_model()).unwrap();
    for options in [r#"{"threads":2}"#, r#"{"threads":2,"language":"en"}"#] {
        let env = model.transcribe_with(
            AudioInput::File(&silence()),
            options,
            r#"{"timeout_ms":1}"#,
            None,
            call(),
        );
        assert_eq!(code(&env), "timeout", "{options}");
    }
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_generous_timeout_changes_nothing() {
    let model = Model::load(&base_model()).unwrap();
    let plain = model.transcribe_file(&silence(), r#"{"threads":2}"#, call());
    let timed = model.transcribe_with(
        AudioInput::File(&silence()),
        r#"{"threads":2}"#,
        r#"{"timeout_ms":600000}"#,
        None,
        call(),
    );
    let result = |e: &str| serde_json::from_str::<Value>(e).unwrap()["result"].clone();
    assert_eq!(result(&plain), result(&timed));
    assert_ne!(result(&timed), Value::Null);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_abort_hook_is_polled_in_the_engine_on_the_calling_thread_and_ends_the_run() {
    let model = Model::load(&base_model()).unwrap();
    let caller = std::thread::current().id();
    let polls = Cell::new(0);
    let off_thread = Cell::new(false);
    // The first two polls are the core's own (before and after decoding); the abort lands
    // on the 4th, which can only come from inside `whisper_full`.
    const STOP_AT: u32 = 4;
    let hook = || {
        polls.set(polls.get() + 1);
        off_thread.set(off_thread.get() || std::thread::current().id() != caller);
        polls.get() >= STOP_AT
    };
    // A forced language skips pre-detection, so every poll comes from `whisper_full`.
    let env = model.transcribe_with(
        AudioInput::File(&silence()),
        r#"{"threads":2,"language":"en"}"#,
        "{}",
        Some(&hook),
        call(),
    );
    assert_eq!(code(&env), "aborted");
    assert_eq!(
        polls.get(),
        STOP_AT,
        "the run must stop at the poll that said stop"
    );
    assert!(
        !off_thread.get(),
        "ADR 0002: callbacks fire on the calling thread"
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_hook_that_never_aborts_changes_nothing() {
    let model = Model::load(&base_model()).unwrap();
    let plain = model.transcribe_file(&silence(), r#"{"threads":2}"#, call());
    let hook = || false;
    let hooked = model.transcribe_with(
        AudioInput::File(&silence()),
        r#"{"threads":2}"#,
        "{}",
        Some(&hook),
        call(),
    );
    let result = |e: &str| serde_json::from_str::<Value>(e).unwrap()["result"].clone();
    assert_eq!(result(&plain), result(&hooked));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_loaded_model_survives_a_timeout_and_an_abort() {
    let model = Model::load(&base_model()).unwrap();
    let before = model.transcribe_file(&silence(), r#"{"threads":2}"#, call());
    let abort = || true;
    let a = model.transcribe_with(
        AudioInput::File(&silence()),
        "{}",
        "{}",
        Some(&abort),
        call(),
    );
    assert_eq!(code(&a), "aborted");
    let t = model.transcribe_with(
        AudioInput::File(&silence()),
        "{}",
        r#"{"timeout_ms":1}"#,
        None,
        call(),
    );
    assert_eq!(code(&t), "timeout");
    let after = model.transcribe_file(&silence(), r#"{"threads":2}"#, call());
    let result = |e: &str| serde_json::from_str::<Value>(e).unwrap()["result"].clone();
    assert_eq!(result(&before), result(&after));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_panicking_hook_does_not_unwind_through_the_engine() {
    let model = Model::load(&base_model()).unwrap();
    let hook = || -> bool { panic!("host bug") };
    let env = model.transcribe_with(
        AudioInput::File(&silence()),
        r#"{"language":"en"}"#,
        "{}",
        Some(&hook),
        call(),
    );
    assert_eq!(code(&env), "internal");
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn run_parameters_are_validated_before_the_audio_is_touched() {
    let model = Model::load(&base_model()).unwrap();
    for run in [
        r#"{"timeout_ms":0}"#,
        r#"{"timeout_ms":-5}"#,
        r#"{"timeout_ms":1.5}"#,
        r#"{"timeout_ms":"1"}"#,
        r#"{"surprise":1}"#,
        r#"{"external_decoder":""}"#,
        r#"{"external_decoder":5}"#,
        "[]",
    ] {
        let env = model.transcribe_with(
            AudioInput::File(std::path::Path::new("/nonexistent.wav")),
            "{}",
            run,
            None,
            call(),
        );
        assert_eq!(code(&env), "invalid_options", "{run}");
    }
    // null and absent mean none; the decoder's location is the audio ticket's, accepted here.
    for run in [
        "",
        "{}",
        r#"{"timeout_ms":null}"#,
        r#"{"external_decoder":false}"#,
    ] {
        let env = model.transcribe_with(AudioInput::File(&silence()), "{}", run, None, call());
        assert_eq!(
            serde_json::from_str::<Value>(&env).unwrap()["ok"],
            true,
            "{run}"
        );
    }
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_engines_blank_audio_annotation_on_silence_is_dropped_and_counted() {
    // The honest annotation case: on 5 s of silence with the language forced to English the
    // engine writes a single `[BLANK_AUDIO]` segment (observed on base, engine 96ec4d98).
    let model = Model::load(&base_model()).unwrap();
    let env = model.transcribe_file(&silence(), r#"{"threads":2,"language":"en"}"#, call());
    validate("envelope", &env);
    let v: Value = serde_json::from_str(&env).unwrap();
    assert_eq!(v["result"]["segments"], serde_json::json!([]));
    assert_eq!(v["result"]["text"], "");
    assert_eq!(v["diag"]["filtered_segments"], 1);
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn a_caller_queued_behind_another_run_still_honours_its_timeout() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let model = std::sync::Arc::new(Model::load(&base_model()).unwrap());
    let long_done = std::sync::Arc::new(AtomicBool::new(false));
    let (m, done) = (model.clone(), long_done.clone());
    let long = std::thread::spawn(move || {
        // One thread on 11 s of speech: seconds, holding the model throughout.
        m.transcribe_file(&jfk_wav(), r#"{"threads":1}"#, call());
        done.store(true, Ordering::SeqCst);
    });
    std::thread::sleep(std::time::Duration::from_millis(500));
    let t = Instant::now();
    let env = model.transcribe_with(
        AudioInput::File(&silence()),
        "{}",
        r#"{"timeout_ms":300}"#,
        None,
        call(),
    );
    let waited = t.elapsed();
    let finished_first = long_done.load(Ordering::SeqCst);
    long.join().unwrap();
    assert_eq!(code(&env), "timeout");
    assert!(
        !finished_first,
        "the long run ended first; the test proves nothing"
    );
    assert!(waited.as_millis() < 1500, "queued caller waited {waited:?}");
}
