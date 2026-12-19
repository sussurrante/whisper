//! Transcription options (options.schema.json): the Native core's own validation.
use sussurrante_whisper_core::options::Options;

fn code(json: &str) -> String {
    Options::from_json(json)
        .map(|_| "ok".to_string())
        .unwrap_or_else(|e| e.code.to_string())
}

#[test]
fn empty_and_null_mean_defaults() {
    for j in [
        "",
        "{}",
        r#"{"language":null,"prompt":null,"threads":null}"#,
    ] {
        let o = Options::from_json(j).unwrap();
        assert!(
            o.language.is_none() && o.prompt.is_none() && o.threads.is_none(),
            "{j}"
        );
    }
}

#[test]
fn accepts_the_four_options_and_engine_codes() {
    let o = Options::from_json(r#"{"model":"base","language":"haw","prompt":"Ciao","threads":2}"#)
        .unwrap();
    assert_eq!(o.language.as_deref(), Some("haw"));
    assert_eq!(o.prompt.as_deref(), Some("Ciao"));
    assert_eq!(o.threads, Some(2));
    assert_eq!(code(r#"{"language":"jw"}"#), "ok");
    assert_eq!(code(r#"{"language":"yue"}"#), "ok");
}

#[test]
fn rejects_what_the_spec_rejects_as_invalid_options() {
    for j in [
        r#"{"language":"english"}"#, // a name, not a code
        r#"{"language":"auto"}"#,    // auto is null
        r#"{"language":"xx"}"#,      // not in the engine's table
        r#"{"language":"EN"}"#,
        r#"{"threads":0}"#,
        r#"{"threads":-1}"#,
        r#"{"threads":1.5}"#,
        r#"{"threads":513}"#,        // above the engine's GGML_MAX_N_THREADS
        r#"{"threads":3000000000}"#, // wrapped to a negative i32 before
        r#"{"threads":4294967295}"#,
        r#"{"threads":99999999999999}"#,
        r#"{"beam_size":5}"#,   // unknown key
        r#"{"Language":"en"}"#, // not snake_case
        r#"["en"]"#,
        "not json",
    ] {
        assert_eq!(code(j), "invalid_options", "{j}");
    }
}

#[test]
fn threads_up_to_the_engine_maximum_are_accepted() {
    assert_eq!(code(r#"{"threads":512}"#), "ok");
    assert_eq!(code(r#"{"threads":1}"#), "ok");
}
