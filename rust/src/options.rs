//! Per-call options. The model is fixed when it is loaded; what can change per call is the
//! language, the prompt, the threads and the timeout.
use std::time::Duration;

/// Options for one call, passed by reference: `Options::new().language("it").threads(2)`.
///
/// Nothing is checked here. A value outside its range (`threads` 0, a language that is not one of
/// the engine's codes) is `invalid_options` from the call, as everywhere in the specification.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Options {
    pub(crate) language: Option<String>,
    pub(crate) prompt: Option<String>,
    pub(crate) threads: Option<u32>,
    pub(crate) timeout: Option<Duration>,
}

impl Options {
    /// All defaults: the language is detected, no prompt, the builder's threads and timeout.
    pub fn new() -> Self {
        Self::default()
    }

    /// Force a language by its engine code (`"en"`, `"it"`). Not set: detect it.
    pub fn language(mut self, code: impl Into<String>) -> Self {
        self.language = Some(code.into());
        self
    }

    /// An initial prompt for the decoder.
    pub fn prompt(mut self, prompt: impl Into<String>) -> Self {
        self.prompt = Some(prompt.into());
        self
    }

    /// The thread count, 1 to 512. Not set: the builder's, else `min(4, available cores)`.
    pub fn threads(mut self, threads: u32) -> Self {
        self.threads = Some(threads);
        self
    }

    /// The Timeout: the caller's limit on the whole call. Best effort under the library adapter:
    /// the run ends at the first poll after it expires (one encoder pass at worst), and a model
    /// load cannot be interrupted. A zero Duration is `invalid_options`.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}
