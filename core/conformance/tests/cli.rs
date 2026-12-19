//! The `comparator` binary: exit status and report.
use std::fs;
use std::process::Command;

const T: &str =
    r#"{"text":"hi","language":"en","language_probability":0.5,"duration_ms":1000,"segments":[]}"#;

const DIAG_PRETTY: &str =
    include_str!("../../../spec/schemas/examples/diagnostics/valid/first-transcription.json");

fn run(driver_t: &str) -> (bool, String) {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir_all(d.path().join("cases/engine")).unwrap();
    fs::create_dir_all(d.path().join("goldens")).unwrap();
    fs::write(
        d.path().join("cases/engine/c1.json"),
        r#"{"id":"c1","spec":"x","since":"1.0","input":{"kind":"file","fixture":"a.wav"},"options":{"model":"base","threads":4},"expect":{"golden":true}}"#,
    )
    .unwrap();
    fs::write(d.path().join("goldens/c1.json"), T).unwrap();
    let diag: serde_json::Value = serde_json::from_str(DIAG_PRETTY).unwrap();
    fs::write(
        d.path().join("out.jsonl"),
        format!(
            r#"{{"case":"c1","package":"core","adapter":"library","envelope":{{"ok":true,"result":{driver_t},"diag":{diag}}}}}"#
        ),
    )
    .unwrap();
    let _ = 0;
    let out = Command::new(env!("CARGO_BIN_EXE_comparator"))
        .args(["--package", "core", "--cases"])
        .arg(d.path().join("cases"))
        .arg("--goldens")
        .arg(d.path().join("goldens"))
        .arg("--driver")
        .arg(d.path().join("out.jsonl"))
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr),
    )
}

#[test]
fn exits_zero_when_every_case_passes() {
    let (ok, out) = run(T);
    assert!(ok, "{out}");
    assert!(out.contains("1 passed"), "{out}");
}

#[test]
fn exits_non_zero_and_names_the_altered_field() {
    let (ok, out) = run(&T.replace("\"hi\"", "\"ho\""));
    assert!(!ok);
    assert!(out.contains("FAIL  c1") && out.contains("$.text"), "{out}");
}
