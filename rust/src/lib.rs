//! Local Whisper speech-to-text: the Rust language package of the Sussurrante Whisper SDK.
//!
//! A [`Whisper`] loads a [`Model`] (the Loaded model; the model is fixed at load), and the
//! model transcribes [`Audio`] into a [`Transcript`], one call at a time. The Native core is
//! compiled into the program (the library adapter), so there is nothing to install at run time.
//! The crate is synchronous, with no async runtime and no framework dependency; from async code,
//! call it inside `spawn_blocking`.
//!
//! ```no_run
//! use sussurrante_whisper::{Audio, Options, Whisper};
//!
//! # fn main() -> Result<(), sussurrante_whisper::Error> {
//! let whisper = Whisper::new();
//! # #[cfg(feature = "download")]
//! whisper.models().download("base", |_done, _total| {})?;
//! let mut model = whisper.load("base")?;
//! let transcript = model.transcribe(Audio::file("talk.mp3"), &Options::new().language("en"))?;
//! println!("{}", transcript.text);
//! # Ok(())
//! # }
//! ```
//!
//! A fake stands in for a [`Model`] in the tests of the code that depends on one:
//!
//! ```
//! use sussurrante_whisper::{Audio, Error, ErrorCategory, FakeTranscriber, Options, Transcriber};
//!
//! let mut fake = FakeTranscriber::new();
//! fake.push_error(Error::new(ErrorCategory::Timeout, "too slow"));
//! let failure = fake.transcribe(Audio::samples(vec![0.0; 16_000]), &Options::new());
//! assert_eq!(failure.unwrap_err().category(), ErrorCategory::Timeout);
//! assert_eq!(fake.calls().len(), 1);
//! ```
//!
//! # What is here
//!
//! File, buffer and samples input, models by ID or by path, the model cache, downloads (the
//! `download` feature, on by default), verification, the error groups, the abort hook
//! ([`AbortHandle`]) and the [`Transcriber`] seam with its [`FakeTranscriber`]. There is no core
//! install (the core is compiled in), no progress hook and no async.
mod abort;
mod audio;
mod cache;
#[cfg(feature = "download")]
mod download;
mod error;
#[cfg(feature = "download")]
mod http;
mod models;
mod options;
pub mod registry;
mod transcriber;
mod transcript;
mod whisper;
mod wire;

pub use abort::AbortHandle;
pub use audio::Audio;
pub use error::{Error, ErrorCategory, ErrorGroup};
pub use models::{ModelState, ModelStatus, Models};
pub use options::Options;
pub use registry::ModelEntry;
pub use transcriber::{FakeCall, FakeTranscriber, Transcriber};
pub use transcript::{Diagnostics, Segment, Transcript, Warning};
pub use whisper::{Ffmpeg, Model, Whisper, WhisperBuilder};

/// Every model of the registry, in the specification's order (the embedded `registry.json`).
pub fn registry() -> &'static [ModelEntry] {
    registry::entries()
}
