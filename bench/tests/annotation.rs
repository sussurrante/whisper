//! The baseline's text is compared with the core's after the same annotation filter (ADR 0007,
//! ADR 0010): the bench crate is engine-free, so it carries its own copy of the rule, and this
//! test pins the copy to the core's source.
use bench::{annotation_filtered_text, is_annotation_only};

/// The text of `fn is_annotation_only` from a source file, whitespace-normalised.
fn rule(source: &str) -> String {
    let at = source
        .find("fn is_annotation_only(t: &str) -> bool {")
        .expect("the rule");
    let body = &source[at..];
    let end = body.find("\n}\n").expect("its end");
    body[..end].split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_rule_is_the_cores_rule_verbatim() {
    let core = include_str!("../../core/whisper-core/src/transcript.rs");
    let ours = include_str!("../src/annotation.rs");
    assert_eq!(
        rule(ours),
        rule(core),
        "bench/src/annotation.rs drifted from core/whisper-core/src/transcript.rs"
    );
}

#[test]
fn annotations_are_dropped_and_speech_is_kept() {
    for gone in [
        "[BLANK_AUDIO]",
        "(music)",
        "[Music]",
        "♪",
        "♪ ♫",
        "  [ applause ] ",
    ] {
        assert!(is_annotation_only(gone.trim()), "{gone}");
    }
    for kept in ["Hello", "[a] b", "(a) (b)", "[x [y]]", "so (maybe)"] {
        assert!(!is_annotation_only(kept), "{kept}");
    }
    assert_eq!(
        annotation_filtered_text(&[" Hello,", " [BLANK_AUDIO]", "  ", " world."]),
        "Hello, world."
    );
    assert_eq!(annotation_filtered_text(&[" [BLANK_AUDIO]"]), "");
}
