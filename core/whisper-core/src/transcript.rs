//! The Transcript (`transcript.schema.json`, wire-format.md) built from the engine's raw
//! segments: trimming, UTF-8 repair, the annotation filter (ADR 0007).
use serde::Serialize;

/// One engine segment: centisecond times and the engine's text bytes.
pub struct RawSegment {
    pub start_cs: i64,
    pub end_cs: i64,
    pub text: Vec<u8>,
}

/// Field order is the spec's key order.
#[derive(Debug, Serialize)]
pub struct Transcript {
    pub text: String,
    pub language: Option<String>,
    pub language_probability: Option<f32>,
    pub duration_ms: u64,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Serialize)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

pub struct Assembled {
    pub transcript: Transcript,
    /// Annotation-only segments dropped (Diagnostics `filtered_segments`).
    pub filtered_segments: u32,
}

pub fn assemble(
    raw: &[RawSegment],
    duration_ms: u64,
    language: Option<String>,
    language_probability: Option<f32>,
) -> Assembled {
    let mut segments = Vec::new();
    let mut joined: Vec<u8> = Vec::new();
    let mut filtered = 0;
    for r in raw {
        let text = String::from_utf8_lossy(&r.text);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        if is_annotation_only(text) {
            filtered += 1;
            continue;
        }
        joined.extend_from_slice(&r.text);
        // The engine rounds times up, so the last end can pass the audio's end: clamp, so
        // 0 <= start <= end <= duration always holds.
        let end_ms = (r.end_cs.max(0) as u64 * 10).min(duration_ms);
        let start_ms = (r.start_cs.max(0) as u64 * 10).min(end_ms);
        segments.push(Segment {
            start_ms,
            end_ms,
            text: text.to_string(),
        });
    }
    let text = String::from_utf8_lossy(&joined).trim().to_string();
    Assembled {
        transcript: Transcript {
            text,
            language,
            language_probability,
            duration_ms,
            segments,
        },
        filtered_segments: filtered,
    }
}

/// A whole trimmed text that is one `[…]` or `(…)` annotation, or only `♪`/`♫`.
fn is_annotation_only(t: &str) -> bool {
    let bracketed = |open: char, close: char| {
        t.strip_prefix(open)
            .and_then(|r| r.strip_suffix(close))
            .is_some_and(|inner| !inner.contains(open) && !inner.contains(close))
    };
    bracketed('[', ']')
        || bracketed('(', ')')
        || t.chars().all(|c| c == '♪' || c == '♫' || c.is_whitespace())
}
