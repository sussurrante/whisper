//! The entry point and the Loaded model.
use crate::audio::{Audio, Borrowed};
use crate::error::{Error, ErrorCategory};
use crate::options::Options;
use crate::transcript::Transcript;
use crate::wire;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sussurrante_whisper_core as core;

/// Where the External decoder (a user-installed ffmpeg) is looked for: only for audio that is not
/// one of the built-in formats.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ffmpeg {
    /// Look for `ffmpeg` on `PATH`.
    #[default]
    Auto,
    /// Never use one.
    Disabled,
    /// The executable's path.
    Path(PathBuf),
}

#[derive(Clone, Debug, Default)]
struct Config {
    ffmpeg: Ffmpeg,
    threads: Option<u32>,
    timeout: Option<Duration>,
}

/// The entry point: settings that outlive one call, and the way to load a model. `Clone + Send + Sync`,
/// cheap to clone.
///
/// Slice limits (#59): the cache root, the mirror, the Hugging Face settings, offline mode and the
/// default model join the builder with model management (#60).
#[derive(Clone, Debug, Default)]
pub struct Whisper {
    config: Arc<Config>,
}

impl Whisper {
    /// A `Whisper` with all the defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// A `Whisper` with settings.
    pub fn builder() -> WhisperBuilder {
        WhisperBuilder::default()
    }

    /// Load a model and hold it in memory for reuse: the model is fixed at load.
    ///
    /// A reference containing `/` is a Custom model, a path to a ggml file. A Model ID (`base`)
    /// resolves through the model cache, which arrives with model management (#60): until then it
    /// is `model_missing`, and the message says to pass a path (`./base.bin`).
    pub fn load(&self, model: &str) -> Result<Model, Error> {
        if !model.contains('/') {
            return Err(Error::new(
                ErrorCategory::ModelMissing,
                format!(
                    "'{model}' is a model ID, and model IDs resolve through the model cache, which this build does not have yet; pass the model's path (for a file here, './{model}')"
                ),
            ));
        }
        let path = PathBuf::from(model);
        let inner = core::Model::load(&path).map_err(Error::from_core)?;
        Ok(Model {
            config: Arc::clone(&self.config),
            path,
            inner: Some(inner),
        })
    }
}

/// Settings for a [`Whisper`].
#[derive(Clone, Debug, Default)]
pub struct WhisperBuilder {
    config: Config,
}

impl WhisperBuilder {
    /// The External decoder's location. Default: [`Ffmpeg::Auto`].
    pub fn ffmpeg(mut self, ffmpeg: Ffmpeg) -> Self {
        self.config.ffmpeg = ffmpeg;
        self
    }

    /// The default thread count for every call; a call's own `threads` wins. Default: the core's
    /// `min(4, available cores)`.
    pub fn threads(mut self, threads: u32) -> Self {
        self.config.threads = Some(threads);
        self
    }

    /// The default Timeout for every call; a call's own `timeout` wins. Default: none.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.config.timeout = Some(timeout);
        self
    }

    pub fn build(self) -> Whisper {
        Whisper {
            config: Arc::new(self.config),
        }
    }
}

/// A Loaded model: held in memory, running one transcription at a time (`&mut self`). `Send + Sync`;
/// share one between threads as `Arc<Mutex<Model>>`. Dropping it frees it.
pub struct Model {
    config: Arc<Config>,
    path: PathBuf,
    /// `None` after a failure that leaves the engine's state in doubt: the next call loads again.
    inner: Option<core::Model>,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model")
            .field("path", &self.path)
            .field("loaded", &self.inner.is_some())
            .finish()
    }
}

/// A failure after which the engine state is discarded, not reused (ADR 0004's runtime rule).
fn discards_the_engine(category: ErrorCategory) -> bool {
    matches!(
        category,
        ErrorCategory::InferenceFailed | ErrorCategory::Internal
    )
}

impl Model {
    /// Transcribe one audio input.
    ///
    /// After an `inference_failed` or `internal` error the engine is discarded and the model loads
    /// itself again on the next call, which then reports `load_ms`.
    pub fn transcribe(&mut self, audio: Audio<'_>, options: &Options) -> Result<Transcript, Error> {
        // The Timeout covers the whole call, a reload included.
        let started = Instant::now();
        let options_json = wire::options_json(
            options.language.as_deref(),
            options.prompt.as_deref(),
            options.threads.or(self.config.threads),
        );
        let run_json =
            wire::run_json(options.timeout.or(self.config.timeout), &self.config.ffmpeg)?;
        let mut load_ms = None;
        if self.inner.is_none() {
            let t = Instant::now();
            self.inner = Some(core::Model::load(&self.path).map_err(Error::from_core)?);
            load_ms = Some(t.elapsed().as_millis() as u64);
        }
        let model = self.inner.as_ref().expect("loaded above");
        let call = core::Call {
            adapter: core::Adapter::Library,
            started,
            load_ms,
        };
        let input = match audio.borrow() {
            Borrowed::File(p) => core::AudioInput::File(p),
            Borrowed::Bytes(b) => core::AudioInput::Buffer(b),
        };
        let run = catch_unwind(AssertUnwindSafe(|| {
            model.transcribe_with(input, &options_json, &run_json, None, call)
        }));
        let result = match run {
            Ok(envelope) => wire::parse_envelope(&envelope),
            Err(_) => Err(Error::new(ErrorCategory::Internal, "the core panicked")),
        };
        match result {
            Ok(mut t) => {
                // Several Loaded models are allowed in Rust (#25 Q3): the core's process-wide
                // warning about it is not one here.
                t.diagnostics
                    .warnings
                    .retain(|w| w.code != "multiple_loaded_models");
                Ok(t)
            }
            Err(e) => {
                if discards_the_engine(e.category()) {
                    self.inner = None;
                }
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_failure_that_leaves_the_engine_in_doubt_discards_it() {
        assert!(discards_the_engine(ErrorCategory::InferenceFailed));
        assert!(discards_the_engine(ErrorCategory::Internal));
        // A stopped run leaves the Loaded model usable (wire-format.md, run outcomes).
        for c in [
            ErrorCategory::Timeout,
            ErrorCategory::Aborted,
            ErrorCategory::InvalidOptions,
            ErrorCategory::AudioCorrupt,
        ] {
            assert!(!discards_the_engine(c), "{c:?}");
        }
    }
}
