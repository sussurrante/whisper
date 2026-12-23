//! The error: one type, carrying one of the specification's error categories. The category is the
//! contract; the message is for people and may change (`spec/errors.json`).
//!
//! Slice limits (#59): the whole list of categories is here so the wire names map one to one, but
//! the `group()` accessor, the `ErrorGroup` type and the checks that produce the categories of
//! model management belong to the models, cache and errors ticket (#60).
use std::fmt;

macro_rules! categories {
    ($($(#[$doc:meta])* $variant:ident = $code:literal,)+) => {
        /// One error category of the specification, named as on the wire by [`ErrorCategory::code`].
        ///
        /// A few categories are never produced by this crate and stay in the list so the names
        /// match the specification: `core_not_installed`, `core_verification_failed`,
        /// `adapter_unavailable`, `core_crashed`, and `platform_unsupported` (an unsupported
        /// target fails the build, not a call).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum ErrorCategory {
            $($(#[$doc])* $variant,)+
        }

        impl ErrorCategory {
            /// The category's name on the wire (`invalid_options`, `timeout`, ...).
            pub fn code(self) -> &'static str {
                match self { $(Self::$variant => $code,)+ }
            }

            /// The category with this wire name, if the specification lists it.
            pub fn from_code(code: &str) -> Option<Self> {
                match code { $($code => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

categories! {
    InvalidOptions = "invalid_options",
    UnknownModel = "unknown_model",
    AudioUnreadable = "audio_unreadable",
    AudioUnsupported = "audio_unsupported",
    AudioCorrupt = "audio_corrupt",
    DecoderFailed = "decoder_failed",
    ModelMissing = "model_missing",
    ModelCorrupt = "model_corrupt",
    ModelFormatUnsupported = "model_format_unsupported",
    ModelLoadFailed = "model_load_failed",
    DownloadFailed = "download_failed",
    VerificationFailed = "verification_failed",
    InsufficientDiskSpace = "insufficient_disk_space",
    Offline = "offline",
    CacheUnusable = "cache_unusable",
    CoreNotInstalled = "core_not_installed",
    CoreVerificationFailed = "core_verification_failed",
    CoreVersionMismatch = "core_version_mismatch",
    PlatformUnsupported = "platform_unsupported",
    CpuUnsupported = "cpu_unsupported",
    AdapterUnavailable = "adapter_unavailable",
    Aborted = "aborted",
    Timeout = "timeout",
    InferenceFailed = "inference_failed",
    CoreCrashed = "core_crashed",
    Internal = "internal",
}

/// What went wrong: an [`ErrorCategory`] and a message. `Send + Sync + 'static`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    category: ErrorCategory,
    message: String,
}

impl Error {
    /// An error of a category, for code that stands in for the crate (fakes, wrappers).
    pub fn new(category: ErrorCategory, message: impl Into<String>) -> Self {
        Error {
            category,
            message: message.into(),
        }
    }

    /// The category: the part of an error that is a promise.
    pub fn category(&self) -> ErrorCategory {
        self.category
    }

    /// A human-readable message. Not contractual.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// From a wire category name. A name the specification does not list is `internal`, said in the
    /// message.
    pub(crate) fn from_code(code: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        match ErrorCategory::from_code(code) {
            Some(category) => Error::new(category, message),
            None => Error::new(
                ErrorCategory::Internal,
                format!("the core reported an unknown category '{code}': {message}"),
            ),
        }
    }

    pub(crate) fn from_core(e: sussurrante_whisper_core::Error) -> Self {
        Error::from_code(e.code, e.message)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.category.code(), self.message)
    }
}

impl std::error::Error for Error {}
