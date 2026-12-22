//! The annotation filter of ADR 0007, as the Native core applies it (`whisper-core/src/transcript.rs`),
//! so that the `whisper-cli` baseline's text can be compared with the core's. A test pins
//! `is_annotation_only` to the core's source, character for character.

/// A whole trimmed text that is one `[…]` or `(…)` annotation, or only `♪`/`♫`.
pub fn is_annotation_only(t: &str) -> bool {
    let bracketed = |open: char, close: char| {
        t.strip_prefix(open)
            .and_then(|r| r.strip_suffix(close))
            .is_some_and(|inner| !inner.contains(open) && !inner.contains(close))
    };
    bracketed('[', ']')
        || bracketed('(', ')')
        || t.chars().all(|c| c == '♪' || c == '♫' || c.is_whitespace())
}

/// The transcript text of raw segments as the core assembles it: empty and annotation-only
/// segments dropped, the rest joined as they are and trimmed.
pub fn annotation_filtered_text(segments: &[&str]) -> String {
    segments
        .iter()
        .filter(|s| !s.trim().is_empty() && !is_annotation_only(s.trim()))
        .copied()
        .collect::<String>()
        .trim()
        .to_string()
}
