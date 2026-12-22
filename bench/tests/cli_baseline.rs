//! The `whisper-cli` baseline runner (#22 Q9, ADR 0010 "Benchmark baseline"): it runs the engine's
//! own CLI at the pinned flags, times each run from outside and writes records of the same shape
//! as the drivers'. Tested with a stand-in script for the CLI; the real one is built by
//! `cargo xtask bench`.
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// A stand-in `whisper-cli`: logs its arguments and writes the `-oj` file the real one writes.
fn fake_cli(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("whisper-cli");
    std::fs::write(
        &path,
        r#"#!/bin/sh
echo "$@" >> "$0.calls"
while [ $# -gt 0 ]; do case "$1" in -of) OF="$2"; shift;; esac; shift; done
printf '{"transcription":[{"text":" Hello,"},{"text":" [BLANK_AUDIO]"},{"text":" (music)"},{"text":" \u266a"},{"text":" world."}]}' > "$OF.json"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn run(dir: &Path, repeats: &str, language: Value) -> (std::process::Output, Vec<Value>) {
    let jobs = dir.join("jobs.json");
    std::fs::write(
        &jobs,
        json!({"model": "tiny", "model_path": "/m/tiny.bin", "model_sha256": "aa",
               "jobs": [{"fixture": "en_clean", "path": "/a/jfk.wav", "fixture_sha256": "bb",
                         "duration_ms": 11000, "language": language, "threads": 3}]})
        .to_string(),
    )
    .unwrap();
    let host = dir.join("host.json");
    std::fs::write(
        &host,
        json!({"indicative": true, "cpu_model": "X", "os": "Linux", "kernel": "k", "cores": 4,
        "target": "t", "core_version": "0", "engine_commit": "e"})
        .to_string(),
    )
    .unwrap();
    let out = dir.join("out.jsonl");
    let o = Command::new(env!("CARGO_BIN_EXE_cli_baseline"))
        .args([
            "--cli",
            &fake_cli(dir).display().to_string(),
            "--repeats",
            repeats,
            "--jobs",
        ])
        .arg(&jobs)
        .arg("--host")
        .arg(&host)
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    let recs = std::fs::read_to_string(&out)
        .map(|t| {
            t.lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect()
        })
        .unwrap_or_default();
    (o, recs)
}

#[test]
fn it_runs_the_pinned_flags_and_records_each_run_as_a_first_transcription() {
    let d = tempfile::tempdir().unwrap();
    let (o, recs) = run(d.path(), "3", json!("en"));
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(recs.len(), 3);
    let calls = std::fs::read_to_string(d.path().join("whisper-cli.calls")).unwrap();
    assert_eq!(
        calls.lines().count(),
        4,
        "one discarded run first, then the repeats"
    );
    let line = calls.lines().next().unwrap();
    for flag in [
        "-m /m/tiny.bin",
        "-f /a/jfk.wav",
        "-t 3",
        "-l en",
        "-ng",
        "-fa",
        "-oj",
        "-np",
    ] {
        assert!(line.contains(flag), "{flag} in {line}");
    }
    for never in ["-ojf", "-owts", "-ml", "-sow", "-nt", "-bs", "-bo"] {
        assert!(
            !line.split(' ').any(|w| w == never),
            "ADR 0010 forbids {never}: {line}"
        );
    }
    for (i, r) in recs.iter().enumerate() {
        assert_eq!(r["adapter"], "whisper-cli");
        assert_eq!(r["package"], "whisper-cli");
        assert_eq!(r["mode"], "first");
        assert_eq!(r["repeat"], i);
        assert_eq!(r["threads"], 3);
        assert_eq!(r["duration_ms"], 11000);
        assert_eq!(r["text"], "Hello, world.");
        assert!(r["diag"].is_null());
        assert!(r["wall_ms"].as_f64().unwrap() > 0.0);
        assert!(r["peak_rss_kb"].as_u64().is_some());
        assert_eq!(r["host"]["cpu_model"], "X");
    }
    assert!(bench::parse(&std::fs::read_to_string(d.path().join("out.jsonl")).unwrap()).is_ok());
}

#[test]
fn the_annotation_filter_of_adr_0007_is_applied_to_the_cli_output() {
    // `[BLANK_AUDIO]`, `(music)` and a lone note are not speech: the core drops them, so the
    // baseline's text must too before anyone compares the two.
    let d = tempfile::tempdir().unwrap();
    let (_, recs) = run(d.path(), "1", json!("en"));
    assert_eq!(recs[0]["text"], "Hello, world.");
}

#[test]
fn no_language_means_auto() {
    let d = tempfile::tempdir().unwrap();
    let (o, _) = run(d.path(), "1", Value::Null);
    assert!(o.status.success());
    let calls = std::fs::read_to_string(d.path().join("whisper-cli.calls")).unwrap();
    assert!(calls.lines().next().unwrap().contains("-l auto"), "{calls}");
}

#[test]
fn a_failing_cli_is_a_hard_error_not_a_record() {
    let d = tempfile::tempdir().unwrap();
    let cli = d.path().join("whisper-cli");
    std::fs::write(&cli, "#!/bin/sh\nexit 3\n").unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    let jobs = d.path().join("jobs.json");
    std::fs::write(&jobs, json!({"model":"tiny","model_path":"/m","jobs":[{"fixture":"f","path":"/a","duration_ms":1,"language":"en","threads":1}]}).to_string()).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_cli_baseline"))
        .args(["--cli"])
        .arg(&cli)
        .args(["--repeats", "1", "--jobs"])
        .arg(&jobs)
        .arg("--out")
        .arg(d.path().join("o.jsonl"))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(!d.path().join("o.jsonl").exists());
}
