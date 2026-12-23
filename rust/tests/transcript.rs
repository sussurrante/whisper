//! The Transcript is the specification's: key order, equality over the spec fields only.
use sussurrante_whisper::{Diagnostics, Segment, Transcript};

fn sample() -> Transcript {
    Transcript::new(
        "ask not",
        Some("en".into()),
        Some(0.97),
        2_000,
        vec![Segment::new(0, 1_500, "ask not")],
    )
}

#[test]
fn serialises_exactly_the_spec_keys_in_the_spec_order_without_diagnostics() {
    let json = serde_json::to_string(&sample()).unwrap();
    assert_eq!(
        json,
        r#"{"text":"ask not","language":"en","language_probability":0.97,"duration_ms":2000,"segments":[{"start_ms":0,"end_ms":1500,"text":"ask not"}]}"#
    );
}

#[test]
fn deserialising_gives_default_diagnostics_and_round_trips() {
    let t: Transcript = serde_json::from_str(&serde_json::to_string(&sample()).unwrap()).unwrap();
    assert_eq!(t, sample());
    assert_eq!(t.diagnostics, Diagnostics::default());
}

#[test]
fn equality_ignores_diagnostics() {
    let mut other = sample();
    other.diagnostics.core_ms = 99;
    other.diagnostics.threads = 7;
    assert_eq!(sample(), other);
    other.text.push('!');
    assert_ne!(sample(), other);
}

#[test]
fn a_silent_transcript_has_null_language_when_nothing_was_detected() {
    let t = Transcript::new("", None, None, 0, vec![]);
    assert_eq!(
        serde_json::to_string(&t).unwrap(),
        r#"{"text":"","language":null,"language_probability":null,"duration_ms":0,"segments":[]}"#
    );
}
