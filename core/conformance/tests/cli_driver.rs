//! The `cli_driver` binary: the conformance cases through the shipped CLI (the process
//! adapter), reporting what the CLI cannot do as skips, never as passes.
#![cfg(unix)]
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn case(dir: &Path, group: &str, id: &str, body: &str) {
    fs::create_dir_all(dir.join(group)).unwrap();
    fs::write(dir.join(group).join(format!("{id}.json")), body).unwrap();
}

struct Run {
    lines: Vec<Value>,
    args_log: String,
    ok: bool,
    stderr: String,
}

fn run(cli_body: &str, cases: &[(&str, &str, &str)]) -> Run {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    for (g, id, b) in cases {
        case(&p.join("cases"), g, id, b);
    }
    fs::create_dir_all(p.join("fixtures")).unwrap();
    fs::write(p.join("fixtures/a.wav"), b"RIFF").unwrap();
    fs::write(p.join("fixtures/b.mp3"), b"ID3").unwrap();
    fs::create_dir_all(p.join("cache/models")).unwrap();
    fs::write(p.join("cache/models/ggml-base.bin"), b"model").unwrap();
    fs::write(
        p.join("registry.json"),
        r#"{"models":[{"id":"base","sha256":"x","source":{"file":"ggml-base.bin"}}]}"#,
    )
    .unwrap();
    let cli = p.join("cli");
    fs::write(
        &cli,
        format!("#!/bin/sh\necho \"$@\" >> \"$ARGS_LOG\"\n{cli_body}\n"),
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_cli_driver"))
        .args(["--cli"])
        .arg(&cli)
        .arg("--cases")
        .arg(p.join("cases"))
        .arg("--fixtures")
        .arg(p.join("fixtures"))
        .arg("--registry")
        .arg(p.join("registry.json"))
        .arg("--out")
        .arg(p.join("out.jsonl"))
        .env("SUSSURRANTE_WHISPER_CACHE_DIR", p.join("cache"))
        .env("ARGS_LOG", p.join("args.log"))
        .env("OMP_THREAD_LIMIT", "1")
        .env("PATH", p.join("nobin"))
        .output()
        .unwrap();
    let text = fs::read_to_string(p.join("out.jsonl")).unwrap_or_default();
    Run {
        lines: text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect(),
        args_log: fs::read_to_string(p.join("args.log")).unwrap_or_default(),
        ok: out.status.success(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

const OK: &str = r#"echo '{"ok":true,"result":{"text":"hi"}}'"#;

fn c(id: &str, input: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","spec":"x","since":"1.0","input":{input},"options":{{"model":"base","threads":4}},"expect":{{"golden":true}}{extra}}}"#
    )
}

#[test]
fn a_file_case_runs_the_cli_with_the_model_options_and_file_and_reports_its_envelope() {
    let r = run(
        OK,
        &[(
            "engine",
            "one",
            &c("one", r#"{"kind":"file","fixture":"a.wav"}"#, ""),
        )],
    );
    assert!(r.ok, "{}", r.stderr);
    let l = &r.lines[0];
    assert_eq!(l["case"], "one");
    assert_eq!(l["package"], "cli");
    assert_eq!(l["adapter"], "process");
    assert_eq!(l["envelope"]["result"]["text"], "hi");
    assert!(r.args_log.contains("transcribe --model"), "{}", r.args_log);
    assert!(r.args_log.contains("ggml-base.bin"));
    assert!(
        r.args_log
            .contains(r#"--options {"model":"base","threads":4}"#),
        "{}",
        r.args_log
    );
    assert!(r.args_log.contains("a.wav"));
}

#[test]
fn a_failure_envelope_is_reported_not_hidden_by_the_exit_status() {
    let r = run(
        r#"echo '{"ok":false,"error":{"category":"audio_missing","message":"m"}}'; exit 1"#,
        &[(
            "errors",
            "e",
            &c("e", r#"{"kind":"file","fixture":"a.wav"}"#, ""),
        )],
    );
    assert!(r.ok, "{}", r.stderr);
    assert_eq!(r.lines[0]["envelope"]["error"]["category"], "audio_missing");
}

#[test]
fn what_the_cli_cannot_do_is_a_reported_skip() {
    let r = run(
        OK,
        &[
            (
                "decoding",
                "samples",
                &c(
                    "samples",
                    r#"{"kind":"samples","fixture":"a.wav"}"#,
                    r#","requires":["surface:samples"]"#,
                ),
            ),
            (
                "errors",
                "abort",
                &c(
                    "abort",
                    r#"{"kind":"file","fixture":"a.wav"}"#,
                    r#","requires":["surface:abort"]"#,
                ),
            ),
            (
                "models",
                "mirror",
                &c(
                    "mirror",
                    r#"{"kind":"file","fixture":"a.wav"}"#,
                    r#","requires":["network:mirror"]"#,
                ),
            ),
            (
                "decoding",
                "ffi",
                &c(
                    "ffi",
                    r#"{"kind":"file","fixture":"a.wav"}"#,
                    r#","requires":["adapter:ffi"]"#,
                ),
            ),
        ],
    );
    assert!(r.ok, "{}", r.stderr);
    let by = |id: &str| r.lines.iter().find(|l| l["case"] == id).unwrap().clone();
    assert_eq!(by("samples")["skipped"], "not_applicable");
    assert_eq!(by("abort")["skipped"], "not_applicable");
    assert_eq!(by("mirror")["skipped"], "environment");
    assert_eq!(by("ffi")["skipped"], "environment");
    assert!(
        r.args_log.is_empty(),
        "the CLI ran for a skipped case: {}",
        r.args_log
    );
}

#[test]
fn a_buffer_case_hands_the_cli_the_bytes_as_a_file() {
    let r = run(
        OK,
        &[(
            "decoding",
            "buf",
            &c("buf", r#"{"kind":"buffer","fixture":"b.mp3"}"#, ""),
        )],
    );
    assert!(r.ok, "{}", r.stderr);
    assert_eq!(r.lines[0]["envelope"]["ok"], true);
    assert!(r.args_log.contains("buf"), "{}", r.args_log);
}

#[test]
fn no_external_decoder_is_passed_to_the_cli_and_the_external_decoder_needs_ffmpeg() {
    let r = run(
        OK,
        &[
            (
                "errors",
                "noext",
                &c(
                    "noext",
                    r#"{"kind":"file","fixture":"a.wav"}"#,
                    r#","requires":["no_external_decoder"]"#,
                ),
            ),
            (
                "decoding",
                "ext",
                &c(
                    "ext",
                    r#"{"kind":"file","fixture":"b.mp3"}"#,
                    r#","requires":["external_decoder"]"#,
                ),
            ),
        ],
    );
    assert!(r.ok, "{}", r.stderr);
    assert!(
        r.args_log.contains(r#"--run {"external_decoder":false}"#),
        "{}",
        r.args_log
    );
    let ext = r.lines.iter().find(|l| l["case"] == "ext").unwrap();
    assert_eq!(ext["skipped"], "environment", "no ffmpeg on the PATH given");
}

#[test]
fn the_hosts_openmp_thread_caps_never_reach_the_cli() {
    let r = run(
        r#"echo "limit=${OMP_THREAD_LIMIT:-unset}" >> "$ARGS_LOG"; echo '{"ok":true,"result":{}}'"#,
        &[(
            "engine",
            "one",
            &c("one", r#"{"kind":"file","fixture":"a.wav"}"#, ""),
        )],
    );
    assert!(r.args_log.contains("limit=unset"), "{}", r.args_log);
}

#[test]
fn a_cli_that_prints_no_envelope_fails_the_driver() {
    let r = run(
        "echo 'usage: ...' >&2; exit 64",
        &[(
            "engine",
            "one",
            &c("one", r#"{"kind":"file","fixture":"a.wav"}"#, ""),
        )],
    );
    assert!(!r.ok);
    assert!(r.stderr.contains("one"), "{}", r.stderr);
}
