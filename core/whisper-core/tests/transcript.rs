//! Spec 1.0 Transcript rules (wire-format.md, ADR 0007), at the assembly seam.
use sussurrante_whisper_core::transcript::{assemble, RawSegment};

fn seg(start_cs: i64, end_cs: i64, text: &str) -> RawSegment {
    RawSegment {
        start_cs,
        end_cs,
        text: text.as_bytes().to_vec(),
    }
}

fn json(raw: &[RawSegment], duration_ms: u64, lang: Option<&str>, p: Option<f32>) -> (String, u32) {
    let a = assemble(raw, duration_ms, lang.map(String::from), p);
    (
        serde_json::to_string(&a.transcript).unwrap(),
        a.filtered_segments,
    )
}

#[test]
fn serialises_keys_in_spec_order_with_milliseconds() {
    let (j, filtered) = json(
        &[seg(0, 760, " And so, my fellow Americans.")],
        11000,
        Some("en"),
        Some(0.75),
    );
    assert_eq!(
        j,
        r#"{"text":"And so, my fellow Americans.","language":"en","language_probability":0.75,"duration_ms":11000,"segments":[{"start_ms":0,"end_ms":7600,"text":"And so, my fellow Americans."}]}"#
    );
    assert_eq!(filtered, 0);
}

#[test]
fn text_joins_untrimmed_segment_bytes_then_trims() {
    let (j, _) = json(
        &[seg(0, 100, " Hello"), seg(100, 200, " world. ")],
        2000,
        Some("en"),
        None,
    );
    assert!(
        j.starts_with(r#"{"text":"Hello world.","language":"en","language_probability":null,"#),
        "{j}"
    );
}

#[test]
fn drops_annotation_only_segments_and_counts_them() {
    let raw = [
        seg(0, 100, " [BLANK_AUDIO]"),
        seg(100, 200, " (music)"),
        seg(200, 300, " ♪♪ "),
        seg(300, 400, " ♫"),
        seg(400, 500, " Hi"),
    ];
    let (j, filtered) = json(&raw, 5000, Some("en"), None);
    assert_eq!(filtered, 4);
    assert!(j.starts_with(r#"{"text":"Hi","#), "{j}");
    assert!(
        j.ends_with(r#""segments":[{"start_ms":4000,"end_ms":5000,"text":"Hi"}]}"#),
        "{j}"
    );
}

#[test]
fn keeps_annotations_inside_speech() {
    let (j, filtered) = json(
        &[
            seg(0, 100, " He said [laughs] and left."),
            seg(100, 200, " [a] and [b]"),
        ],
        2000,
        Some("en"),
        None,
    );
    assert_eq!(filtered, 0);
    assert!(
        j.contains(r#""text":"He said [laughs] and left. [a] and [b]""#),
        "{j}"
    );
}

#[test]
fn silence_gives_an_empty_transcript_with_language_and_duration() {
    let (j, filtered) = json(
        &[seg(0, 2000, " [BLANK_AUDIO]")],
        20000,
        Some("en"),
        Some(0.5),
    );
    assert_eq!(filtered, 1);
    assert_eq!(
        j,
        r#"{"text":"","language":"en","language_probability":0.5,"duration_ms":20000,"segments":[]}"#
    );
}

#[test]
fn drops_segments_that_are_empty_after_trimming_without_counting_them() {
    let (j, filtered) = json(&[seg(0, 100, "  "), seg(100, 200, " Hi")], 2000, None, None);
    assert_eq!(filtered, 0);
    assert!(
        j.contains(r#""segments":[{"start_ms":1000,"end_ms":2000,"text":"Hi"}]"#),
        "{j}"
    );
}

#[test]
fn repairs_a_character_split_across_segments_in_the_text_only() {
    // "é" is C3 A9, split across two segments.
    let raw = [
        RawSegment {
            start_cs: 0,
            end_cs: 100,
            text: b" caf\xC3".to_vec(),
        },
        RawSegment {
            start_cs: 100,
            end_cs: 200,
            text: b"\xA9 ok".to_vec(),
        },
    ];
    let (j, _) = json(&raw, 2000, None, None);
    assert!(j.starts_with("{\"text\":\"café ok\","), "{j}");
    assert!(j.contains("\"text\":\"caf\u{fffd}\""), "{j}");
}

#[test]
fn unknown_language_and_empty_audio_serialise_as_null() {
    let (j, _) = json(&[], 0, None, None);
    assert_eq!(
        j,
        r#"{"text":"","language":null,"language_probability":null,"duration_ms":0,"segments":[]}"#
    );
}

#[test]
fn clamps_segment_times_to_the_audio_duration() {
    // The engine rounds the last end time up: 10 ms of audio, a segment ending at 20 ms.
    let (j, _) = json(&[seg(0, 2, " Hi")], 10, None, None);
    assert!(
        j.contains(r#""segments":[{"start_ms":0,"end_ms":10,"text":"Hi"}]"#),
        "{j}"
    );
    // A segment that starts past the end collapses onto it: start <= end <= duration.
    let (j, _) = json(&[seg(0, 1, " a"), seg(3, 4, " b")], 20, None, None);
    assert!(
        j.contains(r#"{"start_ms":20,"end_ms":20,"text":"b"}"#),
        "{j}"
    );
    assert!(
        j.contains(r#"{"start_ms":0,"end_ms":10,"text":"a"}"#),
        "{j}"
    );
}
