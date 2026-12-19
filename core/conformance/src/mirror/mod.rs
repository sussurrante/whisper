//! The fake mirror (#41, #12 Q9): a local stand-in for Hugging Face and GitHub Releases, so
//! model management and core install are tested against real HTTP with no test hook in any
//! package. Packages reach it only through `HF_ENDPOINT` and `SUSSURRANTE_WHISPER_MIRROR`.
//!
//! Routes (a leading `/case/<id>` selects that conformance case's `mirror` faults):
//! - `GET|HEAD /{owner}/{name}/resolve/{revision}/{file}`: a registry file from the model cache;
//! - `GET|HEAD /{owner}/{name}/releases/download/{tag}/{asset}`: a core release asset from the
//!   core directory (`<core-dir>/<tag>/<asset>`);
//! - `GET /_log` (`/_log/<case>`): the request log as JSONL.
//!
//! Faults are deterministic and expressed in absolute file offsets, so a resume works.

pub mod cache;
pub mod cli;
pub mod fake;
mod http;

pub use http::{Config, Mirror};
