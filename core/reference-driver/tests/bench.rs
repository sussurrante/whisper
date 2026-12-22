//! The core reference driver's bench mode (#48, #22 Q4), observed through its binary.
//! It times each public call from outside and writes JSONL records; it judges nothing and
//! writes no golden. Model-backed tests are `#[ignore]`d; CI runs them with `--include-ignored`.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn driver(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reference_driver"))
        .args(args)
        .output()
        .unwrap()
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn jobs(dir: &Path) -> PathBuf {
    let path = dir.join("jobs.json");
    std::fs::write(
        &path,
        json!({
            "model": "base",
            "jobs": [{
                "fixture": "silence_5s",
                "path": s(&repo().join("spec/conformance/fixtures/silence_5s.wav")),
                "fixture_sha256": "00",
                "duration_ms": 5000,
                "language": "en",
                "threads": 2
            }]
        })
        .to_string(),
    )
    .unwrap();
    path
}

fn bench_args(dir: &Path, repeats: &str, extra: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "--bench".into(),
        repeats.into(),
        "--jobs".into(),
        s(&jobs(dir)),
        "--registry".into(),
        s(&repo().join("spec/registry.json")),
        "--out".into(),
        s(&dir.join("bench.jsonl")),
    ];
    v.extend(extra.iter().map(|x| x.to_string()));
    v
}

#[test]
fn bench_refuses_to_bless_seal_or_check_goldens() {
    let d = tempfile::tempdir().unwrap();
    for flag in ["--bless", "--seal", "--check"] {
        let o = driver(&bench_args(d.path(), "1", &[flag]));
        assert!(!o.status.success(), "{flag}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("--bench") && err.contains(flag), "{err}");
    }
}

#[test]
fn bench_refuses_the_conformance_inputs_too() {
    let d = tempfile::tempdir().unwrap();
    for (flag, value) in [
        ("--cases", "x"),
        ("--fixtures", "x"),
        ("--goldens-root", "x"),
        ("--print-goldens-dir", ""),
    ] {
        let extra: Vec<&str> = if value.is_empty() {
            vec![flag]
        } else {
            vec![flag, value]
        };
        let o = driver(&bench_args(d.path(), "1", &extra));
        assert!(!o.status.success(), "{flag}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("--bench") && err.contains(flag), "{err}");
    }
}

#[test]
fn bench_needs_at_least_one_repeat() {
    let d = tempfile::tempdir().unwrap();
    let o = driver(&bench_args(d.path(), "0", &[]));
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("at least 1"));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn bench_writes_first_and_loaded_records_with_host_and_diagnostics() {
    let d = tempfile::tempdir().unwrap();
    let host = d.path().join("host.json");
    std::fs::write(
        &host,
        json!({"machine": null, "indicative": true, "cpu_model": "X", "os": "Linux", "kernel": "k",
               "cores": 4, "runtime_rust": "rustc test", "load1_before": 0.1,
               "target": "t", "core_version": "0", "engine_commit": "e"})
        .to_string(),
    )
    .unwrap();
    let o = driver(&bench_args(d.path(), "2", &["--host", &s(&host)]));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = std::fs::read_to_string(d.path().join("bench.jsonl")).unwrap();
    let recs: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        recs.len(),
        4,
        "2 First transcriptions + 2 on a Loaded model: {text}"
    );
    let first: Vec<&Value> = recs.iter().filter(|r| r["mode"] == "first").collect();
    let loaded: Vec<&Value> = recs.iter().filter(|r| r["mode"] == "loaded").collect();
    assert_eq!((first.len(), loaded.len()), (2, 2));
    for r in &first {
        assert!(
            r["diag"]["load_ms"].is_u64(),
            "a First transcription reports its load: {r}"
        );
    }
    for r in &loaded {
        assert!(
            r["diag"]["load_ms"].is_null(),
            "a Loaded model has no load_ms: {r}"
        );
    }
    for r in &recs {
        assert_eq!(r["adapter"], "library");
        assert_eq!(r["package"], "core");
        assert_eq!(r["model"], "base");
        assert_eq!(r["fixture"], "silence_5s");
        assert_eq!(r["threads"], 2);
        assert_eq!(r["duration_ms"], 5000);
        let wall = r["wall_ms"].as_f64().unwrap();
        let core = r["diag"]["core_ms"].as_f64().unwrap();
        assert!(
            wall >= core,
            "host wall time cannot be below the core's own: {r}"
        );
        assert!(r["peak_rss_kb"].as_u64().unwrap() > 1000, "{r}");
        assert!(r["cpu_ms"].as_f64().unwrap() >= 0.0);
        assert!(
            r["text"].is_string(),
            "the text is kept for the baseline check: {r}"
        );
        assert_eq!(r["host"]["cpu_model"], "X");
        assert_eq!(r["host"]["runtime"], "rustc test");
        assert!(r["start_unix_ms"].as_u64().unwrap() <= r["end_unix_ms"].as_u64().unwrap());
    }
    // The records are exactly what the summariser reads.
    let parsed = bench::parse(&text).expect("the summariser parses the driver's records");
    assert_eq!(parsed.len(), 4);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn bench_writes_no_golden_and_needs_no_cases() {
    let d = tempfile::tempdir().unwrap();
    let o = driver(&bench_args(d.path(), "1", &[]));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(!d.path().join("goldens").exists());
}
