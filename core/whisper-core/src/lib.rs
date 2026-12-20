//! The Native core library: whisper.cpp behind the envelope (ADR 0002).
//!
//! The library adapter is this crate's API; the process adapter (`whisper-cli`) and the FFI
//! adapter (`whisper-cdylib`) are thin shells over it, so all three share one code path.
pub mod audio;
pub mod cores;
pub mod cpu;
pub mod engine;
pub mod error;
mod model;
pub mod options;
pub mod run;
pub mod transcript;

pub use cores::available_cores;
pub use error::{failure_envelope, Error};
pub use model::{info_json, Adapter, AudioInput, Call, Model, CORE_VERSION, ENGINE_COMMIT, TARGET};
