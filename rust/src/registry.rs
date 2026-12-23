//! The Model registry embedded in this crate (ADR 0003): `resources/registry.json`, a copy that
//! `cargo xtask registry sync` generates from `spec/registry.json`. Never fetched, never extended.
use serde::Deserialize;
use std::sync::OnceLock;

/// The model ID used when none is given (`base`): the registry's own default.
pub const DEFAULT: &str = "base";

/// One model of the registry, read-only.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct ModelEntry {
    /// The Model ID (`base`, `tiny.en`, `large-v3-turbo-q5_0`).
    pub id: String,
    /// `transcription` or `vad`.
    pub kind: String,
    /// `whisper` or `silero`.
    pub family: String,
    /// Whether the model is multilingual; absent for a VAD model.
    #[serde(default)]
    pub multilingual: Option<bool>,
    /// The file's size in bytes.
    pub size: u64,
    /// The file's SHA-256, lowercase hex.
    pub sha256: String,
    pub(crate) source: Source,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Source {
    pub repo: String,
    pub revision: String,
    pub file: String,
}

#[derive(Deserialize)]
struct Raw {
    models: Vec<ModelEntry>,
}

static EMBEDDED: OnceLock<Raw> = OnceLock::new();

fn embedded() -> &'static Raw {
    EMBEDDED.get_or_init(|| {
        serde_json::from_str(include_str!("../resources/registry.json"))
            .expect("the embedded registry is valid (checked by the tests)")
    })
}

/// Every model of the registry, in the specification's order.
pub fn entries() -> &'static [ModelEntry] {
    &embedded().models
}

pub(crate) fn find(id: &str) -> Option<&'static ModelEntry> {
    entries().iter().find(|m| m.id == id)
}
