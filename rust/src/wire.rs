//! The library adapter's wire: the core takes options and run parameters as JSON and answers with
//! an envelope (`wire-format.md`). Nothing here validates; the core does.
use crate::error::{Error, ErrorCategory};
use crate::transcript::{Diagnostics, Transcript};
use crate::whisper::Ffmpeg;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::Duration;

/// `options.schema.json`: only the keys that are set, so an unset key means the default.
pub(crate) fn options_json(
    language: Option<&str>,
    prompt: Option<&str>,
    threads: Option<u32>,
) -> String {
    let mut o = Map::new();
    if let Some(l) = language {
        o.insert("language".into(), json!(l));
    }
    if let Some(p) = prompt {
        o.insert("prompt".into(), json!(p));
    }
    if let Some(t) = threads {
        o.insert("threads".into(), json!(t));
    }
    Value::Object(o).to_string()
}

/// `run.schema.json`: the Timeout in whole milliseconds and the External decoder's location.
pub(crate) fn run_json(timeout: Option<Duration>, ffmpeg: &Ffmpeg) -> Result<String, Error> {
    let mut r = Map::new();
    if let Some(t) = timeout {
        r.insert("timeout_ms".into(), json!(timeout_ms(t)));
    }
    match ffmpeg {
        Ffmpeg::Auto => {}
        Ffmpeg::Disabled => {
            r.insert("external_decoder".into(), json!(false));
        }
        Ffmpeg::Path(p) => {
            let p = p.to_str().ok_or_else(|| {
                Error::new(
                    ErrorCategory::InvalidOptions,
                    "the ffmpeg path is not valid UTF-8",
                )
            })?;
            r.insert("external_decoder".into(), json!(p));
        }
    }
    Ok(Value::Object(r).to_string())
}

/// A Duration as the wire's whole milliseconds, rounded up: a non-zero Timeout is never turned into
/// the invalid zero, and a zero one stays zero (`invalid_options`).
pub(crate) fn timeout_ms(d: Duration) -> u64 {
    let whole = d.as_millis();
    let sub_ms_nanos = d.subsec_nanos() % 1_000_000;
    let ms = whole + u128::from(sub_ms_nanos > 0);
    u64::try_from(ms).unwrap_or(u64::MAX)
}

#[derive(Deserialize)]
struct WireError {
    code: String,
    message: String,
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    result: Option<Transcript>,
    diag: Option<Diagnostics>,
    error: Option<WireError>,
}

/// The envelope the core wrote, as the Transcript with its Diagnostics or as the error.
pub(crate) fn parse_envelope(envelope: &str) -> Result<Transcript, Error> {
    let internal = |why: String| {
        Error::new(
            ErrorCategory::Internal,
            format!("unreadable envelope from the core: {why}"),
        )
    };
    let e: Envelope = serde_json::from_str(envelope).map_err(|e| internal(e.to_string()))?;
    match (e.ok, e.result, e.diag, e.error) {
        (true, Some(mut t), Some(d), None) => {
            t.diagnostics = d;
            Ok(t)
        }
        (false, None, None, Some(err)) => Err(match ErrorCategory::from_code(&err.code) {
            Some(category) => Error::new(category, err.message),
            None => Error::new(
                ErrorCategory::Internal,
                format!(
                    "the core reported an unknown category '{}': {}",
                    err.code, err.message
                ),
            ),
        }),
        _ => Err(internal("not a success and not a failure".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Key order is not part of the wire (and depends on whether another crate in the build turns on
    /// serde_json's `preserve_order`), so compare parsed values.
    fn parsed(json: &str) -> Value {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn only_the_options_that_are_set_are_sent() {
        assert_eq!(parsed(&options_json(None, None, None)), json!({}));
        assert_eq!(
            parsed(&options_json(Some("it"), Some("ciao"), Some(2))),
            json!({"language": "it", "prompt": "ciao", "threads": 2})
        );
    }

    #[test]
    fn the_external_decoder_setting_has_the_wires_three_forms() {
        assert_eq!(parsed(&run_json(None, &Ffmpeg::Auto).unwrap()), json!({}));
        assert_eq!(
            parsed(&run_json(None, &Ffmpeg::Disabled).unwrap()),
            json!({"external_decoder": false})
        );
        assert_eq!(
            parsed(
                &run_json(
                    Some(Duration::from_secs(2)),
                    &Ffmpeg::Path(PathBuf::from("/opt/ffmpeg"))
                )
                .unwrap()
            ),
            json!({"external_decoder": "/opt/ffmpeg", "timeout_ms": 2000})
        );
    }

    #[test]
    fn a_timeout_rounds_up_to_whole_milliseconds_and_zero_stays_zero() {
        assert_eq!(timeout_ms(Duration::ZERO), 0);
        assert_eq!(timeout_ms(Duration::from_nanos(1)), 1);
        assert_eq!(timeout_ms(Duration::from_micros(1500)), 2);
        assert_eq!(timeout_ms(Duration::from_millis(1500)), 1500);
        assert_eq!(timeout_ms(Duration::MAX), u64::MAX);
    }

    #[test]
    fn a_failure_envelope_is_the_error_with_its_category() {
        let e = parse_envelope(r#"{"ok":false,"error":{"code":"audio_corrupt","message":"x"}}"#)
            .unwrap_err();
        assert_eq!(e.category(), ErrorCategory::AudioCorrupt);
        let e =
            parse_envelope(r#"{"ok":false,"error":{"code":"nope","message":"x"}}"#).unwrap_err();
        assert_eq!(e.category(), ErrorCategory::Internal);
        let e = parse_envelope("garbage").unwrap_err();
        assert_eq!(e.category(), ErrorCategory::Internal);
    }
}
