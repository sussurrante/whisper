//! The entry point and the Loaded model.
use crate::audio::{Audio, Borrowed};
use crate::cache;
use crate::error::{Error, ErrorCategory};
use crate::models::{self, Models};
use crate::options::Options;
use crate::registry;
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

/// The settings of a [`Whisper`]. A `None` connection setting reads the environment, as the
/// specification says, when it is used.
#[derive(Clone, Debug, Default)]
pub(crate) struct Config {
    pub(crate) ffmpeg: Ffmpeg,
    pub(crate) threads: Option<u32>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) cache_root: Option<PathBuf>,
    pub(crate) hf_endpoint: Option<String>,
    pub(crate) hf_token: Option<String>,
    pub(crate) offline: Option<bool>,
    pub(crate) default_model: Option<String>,
}

/// The entry point: settings that outlive one call, and the way to load a model. `Clone + Send + Sync`,
/// cheap to clone.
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

    /// Model management: download, list, verify, prune, and where the files are.
    pub fn models(&self) -> Models {
        Models {
            config: Arc::clone(&self.config),
        }
    }

    /// Load a model and hold it in memory for reuse: the model is fixed at load.
    ///
    /// A reference containing `/` is a Custom model, a path to a ggml file, never downloaded or
    /// verified. Anything else is a Model ID of the registry, resolved through the model cache; this
    /// never downloads: a model that is not cached is `model_missing`, and the message names
    /// `models().download`. An ID the registry does not list is `unknown_model`, and a Silero VAD
    /// model is `invalid_options`: it is not a transcription model. A cached file of the wrong size
    /// is `model_corrupt`; its content is not re-hashed here.
    pub fn load(&self, model: &str) -> Result<Model, Error> {
        let path = self.resolve(model)?;
        let inner = core::Model::load(&path).map_err(Error::from_core)?;
        Ok(Model {
            config: Arc::clone(&self.config),
            path,
            inner: Some(inner),
        })
    }

    /// Load the builder's `default_model`, or the registry's default ([`registry::DEFAULT`]).
    pub fn load_default(&self) -> Result<Model, Error> {
        self.load(
            self.config
                .default_model
                .as_deref()
                .unwrap_or(registry::DEFAULT),
        )
    }

    fn resolve(&self, reference: &str) -> Result<PathBuf, Error> {
        if reference.contains('\0') {
            return Err(Error::new(
                ErrorCategory::InvalidOptions,
                "the model reference contains a NUL byte",
            ));
        }
        if reference.contains('/') {
            return Ok(PathBuf::from(reference));
        }
        let entry = models::require(reference)?;
        if entry.kind != "transcription" {
            return Err(Error::new(
                ErrorCategory::InvalidOptions,
                format!(
                    "'{reference}' is a {} model, not a transcription model",
                    entry.kind
                ),
            ));
        }
        let models = self.models();
        let path = models.pinned_path(reference)?;
        if !cache::is_regular(&path) {
            return Err(Error::new(
                ErrorCategory::ModelMissing,
                format!(
                    "model '{reference}' is not in the cache ({}): run models().download(\"{reference}\")",
                    models.cache_root()?.display()
                ),
            ));
        }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size != entry.size {
            return Err(Error::new(
                ErrorCategory::ModelCorrupt,
                format!(
                    "{} is {size} bytes, the registry says {}: remove it and run models().download(\"{reference}\")",
                    path.display(),
                    entry.size
                ),
            ));
        }
        Ok(path)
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

    /// The model cache root. Default: `SUSSURRANTE_WHISPER_CACHE`, else
    /// `$XDG_CACHE_HOME/sussurrante-whisper`, else `~/.cache/sussurrante-whisper`.
    pub fn cache_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.config.cache_root = Some(root.into());
        self
    }

    /// The Hugging Face endpoint models are downloaded from: a base URL that may carry a path.
    /// Default: `HF_ENDPOINT`, else `https://huggingface.co`.
    pub fn hf_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.config.hf_endpoint = Some(endpoint.into());
        self
    }

    /// The Hugging Face token, sent to the endpoint's own origin only. Default: `HF_TOKEN`.
    pub fn hf_token(mut self, token: impl Into<String>) -> Self {
        self.config.hf_token = Some(token.into());
        self
    }

    /// Offline mode: a download that needs the network fails with `offline`. Default:
    /// `HF_HUB_OFFLINE` (`1`, `on`, `yes` or `true`).
    pub fn offline(mut self, offline: bool) -> Self {
        self.config.offline = Some(offline);
        self
    }

    /// The model [`Whisper::load_default`] loads. Default: the registry's, [`registry::DEFAULT`].
    pub fn default_model(mut self, id: impl Into<String>) -> Self {
        self.config.default_model = Some(id.into());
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
            Borrowed::Samples(s) => core::AudioInput::Samples(s),
        };
        // The hook runs on this thread, at the core's polls: an atomic load, nothing that unwinds.
        let hook = options.abort.as_ref().map(|h| move || h.is_aborted());
        let run = catch_unwind(AssertUnwindSafe(|| {
            model.transcribe_with(
                input,
                &options_json,
                &run_json,
                hook.as_ref().map(|h| h as &dyn Fn() -> bool),
                call,
            )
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
                log_warnings(&t.diagnostics);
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

impl crate::transcriber::Transcriber for Model {
    fn transcribe(&mut self, audio: Audio<'_>, options: &Options) -> Result<Transcript, Error> {
        Model::transcribe(self, audio, options)
    }
}

/// Diagnostics warnings also go out through the `log` facade at `warn` (#25 Q13).
fn log_warnings(diagnostics: &crate::transcript::Diagnostics) {
    for w in &diagnostics.warnings {
        log::warn!(target: "sussurrante_whisper", "{}: {}", w.code, w.message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Capture(Mutex<Vec<(log::Level, String)>>);
    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            self.0
                .lock()
                .unwrap()
                .push((r.level(), r.args().to_string()));
        }
        fn flush(&self) {}
    }

    #[test]
    fn each_warning_is_logged_at_warn() {
        static CAPTURE: Capture = Capture(Mutex::new(Vec::new()));
        log::set_logger(&CAPTURE).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
        let mut d = crate::transcript::Diagnostics::default();
        d.warnings
            .push(crate::Warning::new("some_code", "something"));
        log_warnings(&d);
        log_warnings(&crate::transcript::Diagnostics::default());
        let got = CAPTURE.0.lock().unwrap();
        assert_eq!(
            &*got,
            &[(log::Level::Warn, "some_code: something".to_string())]
        );
    }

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
