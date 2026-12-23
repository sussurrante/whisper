//! Local Whisper speech-to-text: the Rust language package of the Sussurrante Whisper SDK.
//!
//! A [`Whisper`] client loads a [`Model`] (the Loaded model; the model is fixed at load), and the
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
//! let mut model = whisper.load("./ggml-base.bin")?;
//! let transcript = model.transcribe(Audio::file("talk.mp3"), &Options::new().language("en"))?;
//! println!("{}", transcript.text);
//! # Ok(())
//! # }
//! ```
//!
//! # What is here yet
//!
//! The first slice (#59): file and buffer input, a model given by path, per-call options. Model
//! IDs, the cache and downloads, the error groups (#60), and the samples input, the abort hook and
//! the `Transcriber` seam (#61) follow.
mod audio;
mod error;
mod options;
mod transcript;
mod whisper;
mod wire;

pub use audio::Audio;
pub use error::{Error, ErrorCategory};
pub use options::Options;
pub use transcript::{Diagnostics, Segment, Transcript, Warning};
pub use whisper::{Ffmpeg, Model, Whisper, WhisperBuilder};
