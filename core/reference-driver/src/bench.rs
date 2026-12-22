//! Bench mode of the core reference driver (#48, #22 Q4), adapter `library`.
//!
//! reference_driver --bench <repeats> --jobs <jobs.json> --registry <registry.json>
//!                  --out <file.jsonl> [--host <host.json>]
//!
//! It times each public call from outside and writes one JSONL record per call (the timings,
//! the CPU time, the peak RSS and the Diagnostics the core returned), without judging them.
//! The summariser (`bench` crate) reads the records; this is not the conformance comparator
//! and writes no golden.
//!
//! One process serves one model, so that `ru_maxrss`, a process-lifetime maximum, is that
//! model's peak. For each job (a fixture and a thread count) it records:
//!
//! - `first`: `repeats` First transcriptions, each loading the model afresh (the load is timed
//!   and goes into `load_ms`, and the host wall time includes it);
//! - `loaded`: one discarded call to settle the first-call allocations (the beam-5 key-value
//!   cache is rebuilt on a model's first call and never shrinks, ADR 0010), then `repeats`
//!   transcriptions on the Loaded model.
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use sussurrante_whisper_core::{Adapter, AudioInput, Call, Model};

pub struct Args {
    pub repeats: u32,
    pub jobs: PathBuf,
    pub registry: PathBuf,
    pub out: PathBuf,
    pub host: Option<PathBuf>,
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `ru_maxrss` in KiB (Linux reports KiB, macOS bytes).
fn peak_rss_kb() -> u64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let v = u.ru_maxrss.max(0) as u64;
    if cfg!(target_os = "macos") {
        v / 1024
    } else {
        v
    }
}

/// The process's current resident set in KiB (Linux `VmRSS`), else its peak so far.
fn current_rss_kb() -> u64 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("VmRSS:"))
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
        })
        .unwrap_or_else(peak_rss_kb)
}

/// User plus system CPU time of this process, in ms.
fn cpu_ms() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let tv = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
    tv(u.ru_utime) + tv(u.ru_stime)
}

fn read_json(p: &Path) -> Result<Value, String> {
    serde_json::from_str(&fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?)
        .map_err(|e| format!("{}: {e}", p.display()))
}

pub fn run(
    a: &Args,
    model_path: impl Fn(&Value, &str) -> Result<(PathBuf, String), String>,
) -> Result<(), String> {
    if a.repeats < 1 {
        return Err("--bench needs at least 1 repeat".into());
    }
    let spec = read_json(&a.jobs)?;
    let model_id = spec["model"].as_str().ok_or("jobs.json has no model")?;
    let jobs = spec["jobs"].as_array().ok_or("jobs.json has no jobs")?;
    let registry = read_json(&a.registry)?;
    let (path, sha) = model_path(&registry, model_id)?;
    let mut host: Map<String, Value> = match &a.host {
        Some(p) => read_json(p)?
            .as_object()
            .cloned()
            .ok_or("host.json is not an object")?,
        None => Map::new(),
    };
    host.entry("indicative").or_insert(Value::Bool(true));
    let runtime = host
        .remove("runtime_rust")
        .unwrap_or_else(|| json!("rust (unrecorded)"));
    host.insert("runtime".into(), runtime);
    let rss_before_load = current_rss_kb();

    let mut lines = String::new();
    for job in jobs {
        let fixture = job["fixture"].as_str().ok_or("job without a fixture")?;
        let audio = PathBuf::from(job["path"].as_str().ok_or("job without a path")?);
        let threads = job["threads"].as_u64().ok_or("job without threads")?;
        let mut options = json!({"model": model_id, "threads": threads});
        if let Some(l) = job["language"].as_str() {
            options["language"] = json!(l);
        }
        let options = options.to_string();
        let record =
            |mode: &str, repeat: u32, start_ms: u64, wall: f64, cpu: f64, envelope: &str| {
                let env: Value = serde_json::from_str(envelope).map_err(|e| e.to_string())?;
                if env["ok"] != true {
                    return Err(format!(
                        "{fixture}: the core returned a failure: {envelope}"
                    ));
                }
                Ok::<String, String>(
                    json!({
                        "kind": "bench", "package": "core", "adapter": "library", "mode": mode,
                        "model": model_id, "model_sha256": sha, "fixture": fixture,
                        "fixture_sha256": job["fixture_sha256"], "duration_ms": job["duration_ms"],
                        "threads": threads, "repeat": repeat, "wall_ms": wall, "cpu_ms": cpu,
                        "peak_rss_kb": peak_rss_kb(), "rss_before_load_kb": rss_before_load,
                        "start_unix_ms": start_ms, "end_unix_ms": unix_ms(),
                        "diag": env["diag"], "text": env["result"]["text"], "host": host,
                    })
                    .to_string(),
                )
            };
        for repeat in 0..a.repeats {
            let (cpu0, start_ms, started) = (cpu_ms(), unix_ms(), Instant::now());
            let t = Instant::now();
            let model = Model::load(&path).map_err(|e| format!("loading '{model_id}': {e}"))?;
            let load_ms = t.elapsed().as_millis() as u64;
            let call = Call {
                adapter: Adapter::Library,
                started,
                load_ms: Some(load_ms),
            };
            let env = model.transcribe_with(AudioInput::File(&audio), &options, "{}", None, call);
            let wall = started.elapsed().as_secs_f64() * 1000.0;
            lines.push_str(&record(
                "first",
                repeat,
                start_ms,
                wall,
                cpu_ms() - cpu0,
                &env,
            )?);
            lines.push('\n');
        }
        let model = Model::load(&path).map_err(|e| format!("loading '{model_id}': {e}"))?;
        for repeat in 0..=a.repeats {
            let (cpu0, start_ms, started) = (cpu_ms(), unix_ms(), Instant::now());
            let call = Call {
                adapter: Adapter::Library,
                started,
                load_ms: None,
            };
            let env = model.transcribe_with(AudioInput::File(&audio), &options, "{}", None, call);
            let wall = started.elapsed().as_secs_f64() * 1000.0;
            let line = record(
                "loaded",
                repeat.saturating_sub(1),
                start_ms,
                wall,
                cpu_ms() - cpu0,
                &env,
            )?;
            if repeat > 0 {
                lines.push_str(&line);
                lines.push('\n');
            }
        }
    }
    if let Some(p) = a.out.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(&a.out, lines).map_err(|e| format!("{}: {e}", a.out.display()))
}
