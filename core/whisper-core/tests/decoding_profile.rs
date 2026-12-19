#![recursion_limit = "512"]
//! ADR 0010: the Decoding profile, every field of both engine structs, as the shim assigns them.
//! The expected values are transcribed from the ADR's table, not computed from the code.

use serde_json::{json, Value};
use sussurrante_whisper_core::engine::effective_decoding_profile;

fn close(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-6 * y.abs().max(1.0),
        _ => a == b,
    }
}

fn assert_profile(actual: &Value, expected: &Value) {
    let (a, e) = (actual.as_object().unwrap(), expected.as_object().unwrap());
    let mut wrong = Vec::new();
    for (k, want) in e {
        match a.get(k) {
            Some(got) if close(got, want) => {}
            got => wrong.push(format!("{k}: want {want}, got {got:?}")),
        }
    }
    for k in a.keys().filter(|k| !e.contains_key(*k)) {
        wrong.push(format!("{k}: not in the ADR table"));
    }
    assert!(
        wrong.is_empty(),
        "profile differs from ADR 0010:\n{}",
        wrong.join("\n")
    );
}

fn profile(threads: i32, language: Option<&str>, prompt: Option<&str>) -> Value {
    serde_json::from_str(&effective_decoding_profile(threads, language, prompt)).unwrap()
}

#[test]
fn full_params_match_adr_0010() {
    let p = profile(3, Some("de"), Some("Hallo"));
    assert_profile(
        &p["full"],
        &json!({
            "strategy": "beam_search",
            "beam_size": 5,
            "patience": -1.0,
            "best_of": 5,
            "temperature": 0.0,
            "temperature_inc": 0.2,
            "entropy_thold": 2.4,
            "logprob_thold": -1.0,
            "no_speech_thold": 0.6,
            "no_context": true,
            "n_max_text_ctx": 16384,
            "initial_prompt": "Hallo",
            "carry_initial_prompt": false,
            "language": "de",
            "detect_language": false,
            "n_threads": 3,
            "suppress_blank": true,
            "suppress_nst": false,
            "max_initial_ts": 1.0,
            "length_penalty": -1.0,
            "translate": false,
            "single_segment": false,
            "no_timestamps": false,
            "token_timestamps": false,
            "split_on_word": false,
            "tdrz_enable": false,
            "debug_mode": false,
            "vad": false,
            "max_len": 0,
            "max_tokens": 0,
            "audio_ctx": 0,
            "offset_ms": 0,
            "duration_ms": 0,
            "suppress_regex": null,
            "prompt_tokens": null,
            "prompt_n_tokens": 0,
            "vad_model_path": null,
            "new_segment_callback": false,
            "encoder_begin_callback": false,
            "logits_filter_callback": false,
            "progress_callback": false,
            "abort_callback": false,
            "grammar_rules": null,
            "n_grammar_rules": 0,
            "i_start_rule": 0,
            "grammar_penalty": 100.0,
            "print_special": false,
            "print_progress": false,
            "print_realtime": false,
            "print_timestamps": false,
            "thold_pt": 0.01,
            "thold_ptsum": 0.01,
            "vad_threshold": 0.5,
            "vad_min_speech_duration_ms": 250,
            "vad_min_silence_duration_ms": 100,
            "vad_max_speech_duration_s": 3.40282347e38,
            "vad_speech_pad_ms": 30,
            "vad_samples_overlap": 0.1
        }),
    );
}

#[test]
fn context_params_match_adr_0010() {
    let p = profile(1, None, None);
    assert_profile(
        &p["context"],
        &json!({
            "use_gpu": false,
            "flash_attn": true,
            "dtw_token_timestamps": false,
            "gpu_device": 0,
            "dtw_aheads_preset": 0,
            "dtw_n_top": -1,
            "dtw_n_heads": 0,
            "dtw_mem_size": 134217728
        }),
    );
}

#[test]
fn absent_options_are_null_in_the_profile() {
    let p = profile(1, None, None);
    assert_eq!(p["full"]["initial_prompt"], Value::Null);
    assert_eq!(p["full"]["language"], Value::Null);
}
