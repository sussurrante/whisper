//! The benchmark summariser (#22 Q4).
//!
//! The conformance drivers' bench mode writes one JSONL record per timed public call and judges
//! nothing. This crate reads those records, groups them, computes the median, min and max over
//! the repeats, derives **Package overhead** (host wall time minus `core_ms`), the real-time
//! factor and the queue throughput, and renders a Markdown table. It is not the conformance
//! comparator and nothing in the repository gates on it.
//!
//! Terms follow `CONTEXT.md`: a **First transcription** loads its model (the load is included in
//! its time), a transcription on a **Loaded model** does not. Page-cache coldness is never
//! measured: the model file is read from a warm page cache, and the rendered report says so.

mod annotation;
mod publish;
mod record;
mod render;
mod summary;

pub use annotation::{annotation_filtered_text, is_annotation_only};
pub use publish::{publishable, IDLE_LOAD1_MAX, MIN_REPEATS};
pub use record::{parse, Diag, Host, Queue, Record};
pub use render::render;
pub use summary::{
    baseline_text_differences, summarise, text_disagreements, BaselineDifference, Group, Stat,
};
