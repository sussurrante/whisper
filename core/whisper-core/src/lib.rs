//! The Native core library: whisper.cpp behind the envelope (ADR 0002).
//!
//! The library adapter is this crate's API; the process adapter (`whisper-cli`) and the FFI
//! adapter (`whisper-cdylib`) are thin shells over it, so all three share one code path.
mod audio;
pub mod engine;
pub mod error;
mod model;
pub mod options;
pub mod transcript;

pub use error::{failure_envelope, Error};
pub use model::{
    available_cores, info_json, Adapter, Call, Model, CORE_VERSION, ENGINE_COMMIT, TARGET,
};
