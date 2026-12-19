//! Transcription options (`options.schema.json`). The schema checks the shape; membership of
//! the language in the engine's table is the Native core's check (wire-format.md).
use crate::engine;
use crate::error::Error;
use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    /// A Model ID or a path. The model is already loaded when options arrive, so the core
    /// accepts the key (the schema allows it) and ignores it.
    #[serde(default, rename = "model")]
    _model: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub threads: Option<u32>,
}

impl Options {
    /// Parse and validate. An empty string means `{}`.
    pub fn from_json(json: &str) -> Result<Options, Error> {
        let json = if json.trim().is_empty() { "{}" } else { json };
        let bad = |e: String| Error::new("invalid_options", e);
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| bad(e.to_string()))?;
        if !v.is_object() {
            return Err(bad("options must be a JSON object".into()));
        }
        let o: Options = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
        if let Some(t) = o.threads {
            // The engine's own ceiling (GGML_MAX_N_THREADS): above it the engine hangs or throws.
            if t == 0 || i32::try_from(t).map_or(true, |t| t > engine::MAX_THREADS) {
                return Err(Error::new(
                    "invalid_options",
                    format!("threads must be between 1 and {}", engine::MAX_THREADS),
                ));
            }
        }
        if let Some(code) = &o.language {
            if !engine::is_language_code(code) {
                return Err(Error::new(
                    "invalid_options",
                    format!("'{code}' is not one of the engine's language codes"),
                ));
            }
        }
        if o.prompt.as_deref().is_some_and(|p| p.contains('\0')) {
            return Err(Error::new("invalid_options", "prompt contains a NUL byte"));
        }
        Ok(o)
    }
}
