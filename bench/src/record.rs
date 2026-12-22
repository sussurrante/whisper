use serde::Deserialize;

/// The Diagnostics the core returned for the call (`spec/schemas/diagnostics.schema.json`).
#[derive(Debug, Clone, Deserialize)]
pub struct Diag {
    pub target: String,
    pub core_version: String,
    pub engine_commit: String,
    pub threads: u32,
    pub available_cores: u32,
    pub load_ms: Option<u64>,
    pub decode_ms: u64,
    pub inference_ms: u64,
    pub core_ms: u64,
}

/// What the run states about the machine; `cargo xtask bench` captures it once and hands it to
/// every driver, which copies it into each of its records.
#[derive(Debug, Clone, Deserialize)]
pub struct Host {
    /// The hardware's name, given by the maintainer. `None` for an unnamed machine.
    pub machine: Option<String>,
    /// True unless the run was made as a published run (named, idle, enough repeats).
    pub indicative: bool,
    #[serde(default)]
    pub ci: bool,
    pub cpu_model: String,
    pub os: String,
    pub kernel: String,
    pub cores: u32,
    #[serde(default)]
    pub affinity_cores: Option<u32>,
    /// The affinity mask as written (`0-7`): the pinning, as `taskset` set it.
    #[serde(default)]
    pub affinity_list: Option<String>,
    /// One-minute load average read just before the run started.
    #[serde(default)]
    pub load1_before: Option<f64>,
    #[serde(default)]
    pub runtime: String,
    pub target: String,
    pub core_version: String,
    pub engine_commit: String,
    /// Each measured fixture: SHA-256, duration and provenance (fetched, pinned, derived,
    /// synthetic); a pinned one also `source_url`, `source_sha256`, `licence` and `source_page`.
    #[serde(default)]
    pub fixtures: std::collections::BTreeMap<String, serde_json::Value>,
    /// What the run could not measure, and why.
    #[serde(default)]
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Queue {
    pub workers: u32,
    #[serde(default)]
    pub worker: u32,
    /// Which independent window of this shape (each repeat is a fresh start of all workers).
    #[serde(default)]
    pub run: u32,
}

/// One timed public call.
#[derive(Debug, Clone, Deserialize)]
pub struct Record {
    pub package: String,
    /// `library`, `ffi`, `process`, or `whisper-cli` (the baseline).
    pub adapter: String,
    /// `first` (the load is included) or `loaded`.
    pub mode: String,
    pub model: String,
    pub fixture: String,
    /// The audio's length: the RTF's denominator.
    pub duration_ms: u64,
    /// The threads the call asked for; the effective count is in `diag`.
    pub threads: u32,
    pub repeat: u32,
    pub wall_ms: f64,
    #[serde(default)]
    pub cpu_ms: Option<f64>,
    #[serde(default)]
    pub peak_rss_kb: Option<u64>,
    #[serde(default)]
    pub rss_before_load_kb: Option<u64>,
    #[serde(default)]
    pub diag: Option<Diag>,
    #[serde(default)]
    pub start_unix_ms: Option<u64>,
    #[serde(default)]
    pub end_unix_ms: Option<u64>,
    #[serde(default)]
    pub queue: Option<Queue>,
    /// The transcript text, kept so that the baseline can be shown to decode the same way.
    #[serde(default)]
    pub text: Option<String>,
    pub host: Host,
}

/// Parses JSONL; an error names the line.
pub fn parse(text: &str) -> Result<Vec<Record>, String> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| serde_json::from_str(l).map_err(|e| format!("line {}: {e}", i + 1)))
        .collect()
}
