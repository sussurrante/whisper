//! cli_baseline --cli <whisper-cli> --repeats <n> --jobs <jobs.json> --out <file.jsonl> [--host <host.json>]
//!
//! The only comparison the method allows (#22 Q9): the engine's own `whisper-cli`, built from the
//! same engine commit, run as ADR 0010's "Benchmark baseline" says:
//!
//!     whisper-cli -m <model> -f <audio> -t <threads> -l <lang|auto> -ng -fa -oj -np
//!
//! with no decoding flag, so its beam-5 default matches the Decoding profile. Each run loads the
//! model, so every record is a First transcription. One discarded run goes first. The host wall
//! time is measured around the spawn, and the child's CPU time and peak RSS come from `wait4`.
//! Records have the drivers' shape (with `diag` null) and keep the text, so the summariser can
//! show that the baseline decodes the way the core does.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

struct Run {
    wall_ms: f64,
    cpu_ms: f64,
    peak_rss_kb: u64,
}

/// Spawns the CLI and waits with `wait4`, so the child's rusage is its own.
fn run_once(cli: &Path, args: &[String]) -> Result<Run, String> {
    let started = Instant::now();
    let child = Command::new(cli)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", cli.display()))?;
    let mut status = 0;
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::wait4(child.id() as i32, &mut status, 0, &mut ru) };
    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
    if r < 0 {
        return Err("wait4 failed".into());
    }
    if !libc::WIFEXITED(status) || libc::WEXITSTATUS(status) != 0 {
        return Err(format!("{} failed (wait status {status})", cli.display()));
    }
    let tv = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
    let rss = ru.ru_maxrss.max(0) as u64;
    Ok(Run {
        wall_ms,
        cpu_ms: tv(ru.ru_utime) + tv(ru.ru_stime),
        peak_rss_kb: if cfg!(target_os = "macos") {
            rss / 1024
        } else {
            rss
        },
    })
}

fn read_json(p: &Path) -> Result<Value, String> {
    serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?)
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// The text of `-oj` output: the segments' texts after the core's annotation filter (ADR 0007),
/// joined and trimmed.
fn text_of(json_file: &Path) -> Result<String, String> {
    let v = read_json(json_file)?;
    let parts: Vec<&str> = v["transcription"]
        .as_array()
        .ok_or("no transcription in the CLI's JSON")?
        .iter()
        .filter_map(|s| s["text"].as_str())
        .collect();
    Ok(bench::annotation_filtered_text(&parts))
}

fn go() -> Result<(), String> {
    let (mut cli, mut repeats, mut jobs, mut out, mut host) = (None, 0u32, None, None, None);
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--cli" => cli = Some(PathBuf::from(val()?)),
            "--repeats" => repeats = val()?.parse().map_err(|_| "--repeats is a number")?,
            "--jobs" => jobs = Some(PathBuf::from(val()?)),
            "--out" => out = Some(PathBuf::from(val()?)),
            "--host" => host = Some(PathBuf::from(val()?)),
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    let cli = cli.ok_or("--cli is required")?;
    let jobs = read_json(&jobs.ok_or("--jobs is required")?)?;
    let out = out.ok_or("--out is required")?;
    if repeats < 1 {
        return Err("--repeats needs at least 1".into());
    }
    let mut host: Map<String, Value> = match host {
        Some(p) => read_json(&p)?
            .as_object()
            .cloned()
            .ok_or("host.json is not an object")?,
        None => Map::new(),
    };
    host.entry("indicative").or_insert(Value::Bool(true));
    host.remove("runtime_rust");
    host.insert(
        "runtime".into(),
        json!("whisper-cli (the engine's own CLI)"),
    );
    let model = jobs["model"].as_str().ok_or("jobs.json has no model")?;
    let model_path = jobs["model_path"]
        .as_str()
        .ok_or("jobs.json has no model_path")?;
    let scratch = tempdir()?;
    let mut lines = String::new();
    for job in jobs["jobs"].as_array().ok_or("jobs.json has no jobs")? {
        let threads = job["threads"].as_u64().ok_or("job without threads")?;
        let lang = job["language"].as_str().unwrap_or("auto");
        let prefix = scratch.join("out");
        let args: Vec<String> = [
            "-m",
            model_path,
            "-f",
            job["path"].as_str().ok_or("job without a path")?,
            "-t",
            &threads.to_string(),
            "-l",
            lang,
            "-ng",
            "-fa",
            "-oj",
            "-np",
            "-of",
            &prefix.display().to_string(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let json_file = prefix.with_extension("json");
        run_once(&cli, &args)?; // discarded: primes the page cache
        for repeat in 0..repeats {
            let _ = std::fs::remove_file(&json_file);
            let start = unix_ms();
            let r = run_once(&cli, &args)?;
            let text = text_of(&json_file)?;
            lines.push_str(
                &json!({
                    "kind": "bench", "package": "whisper-cli", "adapter": "whisper-cli", "mode": "first",
                    "model": model, "model_sha256": jobs["model_sha256"], "fixture": job["fixture"],
                    "fixture_sha256": job["fixture_sha256"], "duration_ms": job["duration_ms"],
                    "threads": threads, "repeat": repeat, "wall_ms": r.wall_ms, "cpu_ms": r.cpu_ms,
                    "peak_rss_kb": r.peak_rss_kb, "start_unix_ms": start, "end_unix_ms": unix_ms(),
                    "diag": null, "text": text, "host": host,
                })
                .to_string(),
            );
            lines.push('\n');
        }
    }
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, lines).map_err(|e| format!("{}: {e}", out.display()))
}

fn tempdir() -> Result<PathBuf, String> {
    let d = std::env::temp_dir().join(format!("cli-baseline-{}-{}", std::process::id(), unix_ms()));
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn main() -> ExitCode {
    match go() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cli_baseline: {e}");
            ExitCode::FAILURE
        }
    }
}
