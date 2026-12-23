//! The Transcript and its Diagnostics (`transcript.schema.json`, `diagnostics.schema.json`).
use serde::{Deserialize, Serialize};

/// A contiguous span of the transcript, as Whisper emits it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

impl Segment {
    pub fn new(start_ms: u64, end_ms: u64, text: impl Into<String>) -> Self {
        Segment {
            start_ms,
            end_ms,
            text: text.into(),
        }
    }
}

/// The result of a transcription. Serialising it gives exactly the specification's JSON (the keys in
/// the spec's order, no Diagnostics); deserialising leaves the Diagnostics at their default.
///
/// Equality compares the specification's fields only: Diagnostics are run-dependent, and
/// whether two Transcripts agree is the conformance suite's question.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Transcript {
    pub text: String,
    /// The detected or forced language; `None` when nothing was detected.
    pub language: Option<String>,
    /// Only for a detected language.
    pub language_probability: Option<f32>,
    pub duration_ms: u64,
    pub segments: Vec<Segment>,
    /// Run-dependent facts; never part of the JSON or of equality.
    #[serde(skip)]
    pub diagnostics: Diagnostics,
}

impl Transcript {
    /// A Transcript with default Diagnostics (for fakes and tests).
    pub fn new(
        text: impl Into<String>,
        language: Option<String>,
        language_probability: Option<f32>,
        duration_ms: u64,
        segments: Vec<Segment>,
    ) -> Self {
        Transcript {
            text: text.into(),
            language,
            language_probability,
            duration_ms,
            segments,
            diagnostics: Diagnostics::default(),
        }
    }
}

impl PartialEq for Transcript {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
            && self.language == other.language
            && self.language_probability == other.language_probability
            && self.duration_ms == other.duration_ms
            && self.segments == other.segments
    }
}

/// A warning the Native core attached to a run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Warning {
    pub code: String,
    pub message: String,
}

impl Warning {
    /// A warning, for fakes and tests.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Warning {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// Run-dependent facts about one transcription. The values are never compared by the conformance
/// suite; the names are the wire's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Diagnostics {
    /// `library` for this crate.
    pub adapter: String,
    pub target: String,
    pub core_version: String,
    pub engine_commit: String,
    /// The threads the run really had.
    pub threads: u32,
    pub available_cores: u32,
    /// `None` when the model was loaded before the call.
    pub load_ms: Option<u64>,
    pub decode_ms: u64,
    pub inference_ms: u64,
    pub core_ms: u64,
    /// The decoder that ran: a built-in format (`wav`, `mp3`, `flac`, `ogg`), `external` or `samples`.
    pub decoder: String,
    pub filtered_segments: u32,
    pub warnings: Vec<Warning>,
}
