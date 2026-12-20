//! Measures what the beam-5 Decoding profile allocates on a Loaded model (ADR 0010, #37):
//! the engine's own KV-cache figures at load, every allocation of 1 MB or more in the first
//! call and in the second, and RSS at each step. One JSON object on stdout.
//!
//! cargo run --release -p sussurrante-whisper-core --example kv_cache -- --model <ggml file> --audio <wav> [--threads 4]
#[path = "../tests/support/alloc_probe.rs"]
mod alloc_probe;

use std::path::PathBuf;
use std::time::Instant;
use sussurrante_whisper_core::engine::{set_kv_log_capture, take_kv_log};
use sussurrante_whisper_core::{Adapter, Call, Model};

fn rss_kb() -> u64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        return status
            .lines()
            .find_map(|l| l.strip_prefix("VmRSS:"))
            .unwrap()
            .trim()
            .trim_end_matches(" kB")
            .parse()
            .unwrap();
    }
    // No /proc (macOS): ask ps, in kB.
    let o = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
}

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

/// `kv self size  =    6.29 MB` -> 6.29
fn mb(log: &str, label: &str) -> f64 {
    log.lines()
        .find(|l| l.contains(label))
        .and_then(|l| l.split('=').nth(1))
        .map(|v| v.trim().trim_end_matches("MB").trim().parse().unwrap())
        .unwrap_or_else(|| panic!("no `{label}` in the engine log:\n{log}"))
}

fn main() {
    let model_path = PathBuf::from(arg("--model").expect("--model"));
    let audio = PathBuf::from(arg("--audio").expect("--audio"));
    let options = format!(
        r#"{{"threads":{}}}"#,
        arg("--threads").unwrap_or("4".into())
    );
    set_kv_log_capture(true);
    let rss_start = rss_kb();
    let model = Model::load(&model_path).expect("load");
    let (rss_loaded, log) = (rss_kb(), take_kv_log());
    let load_allocs = alloc_probe::take_big_allocations();
    let run = || {
        let env = model.transcribe_file(
            &audio,
            &options,
            Call {
                adapter: Adapter::Library,
                started: Instant::now(),
                load_ms: None,
            },
        );
        assert!(env.contains(r#""ok":true"#), "{env}");
        (rss_kb(), alloc_probe::take_big_allocations())
    };
    let (rss_first, first) = run();
    let (rss_second, second) = run();
    let mb_of = |v: &[usize]| v.iter().map(|b| *b as f64 / 1e6).collect::<Vec<_>>();
    let out = serde_json::json!({
        "model": model_path.file_name().unwrap().to_string_lossy(),
        "threads": options,
        "engine_log_mb": {
            "kv_self_at_load": mb(&log, "kv self size"),
            "kv_cross": mb(&log, "kv cross size"),
            "kv_pad": mb(&log, "kv pad"),
        },
        "allocations_mb_1mb_or_more": {
            "load": mb_of(&load_allocs),
            "first_call": mb_of(&first),
            "second_call": mb_of(&second),
        },
        "rss_kb": {
            "before_load": rss_start,
            "loaded": rss_loaded,
            "after_first_call": rss_first,
            "after_second_call": rss_second,
        },
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
