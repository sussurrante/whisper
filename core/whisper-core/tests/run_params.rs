//! Run parameters (run.schema.json) that have a wire form: the core reads `external_decoder`.
use std::path::PathBuf;
use sussurrante_whisper_core::audio::ExternalDecoder;
use sussurrante_whisper_core::run::RunParams;

#[test]
fn empty_null_and_absent_mean_auto_detect() {
    for j in ["", "{}", r#"{"external_decoder":null}"#] {
        assert_eq!(
            RunParams::from_json(j).unwrap().external_decoder,
            ExternalDecoder::Auto,
            "{j}"
        );
    }
}

#[test]
fn false_is_off_and_a_string_is_a_path() {
    assert_eq!(
        RunParams::from_json(r#"{"external_decoder":false}"#)
            .unwrap()
            .external_decoder,
        ExternalDecoder::Off
    );
    assert_eq!(
        RunParams::from_json(r#"{"external_decoder":"/usr/bin/ffmpeg"}"#)
            .unwrap()
            .external_decoder,
        ExternalDecoder::Path(PathBuf::from("/usr/bin/ffmpeg"))
    );
}

#[test]
fn anything_else_is_invalid_options() {
    for j in [
        r#"{"external_decoder":true}"#,
        r#"{"external_decoder":""}"#,
        r#"{"external_decoder":3}"#,
        r#"{"surprise":1}"#,
        r#"[]"#,
        r#"not json"#,
    ] {
        let e = RunParams::from_json(j)
            .err()
            .unwrap_or_else(|| panic!("{j} was accepted"));
        assert_eq!(e.code, "invalid_options", "{j}");
    }
}

#[test]
fn the_timeout_is_accepted_here_and_enforced_by_its_own_ticket() {
    assert!(RunParams::from_json(r#"{"timeout_ms":1000}"#).is_ok());
    assert!(RunParams::from_json(r#"{"timeout_ms":0}"#).is_err());
}
