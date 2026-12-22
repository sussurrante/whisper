//! `cargo xtask release readiness`: read-only, and only a `fail` makes it exit non-zero.
use std::fs;
use std::process::{Command, Output};

fn readiness(root: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["release", "readiness", "--offline", "--root"])
        .arg(root)
        .output()
        .unwrap()
}

fn put(root: &std::path::Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

#[test]
fn a_dry_run_pin_is_a_fail_and_a_missing_pin_is_pending() {
    let d = tempfile::tempdir().unwrap();
    put(
        d.path(),
        "Cargo.toml",
        "[workspace.package]\nversion = \"1.0.0\"\n",
    );
    let o = readiness(d.path());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("pending  pin-file"), "{out}");
    assert!(out.contains("NOT READY"), "{out}");

    put(
        d.path(),
        "php/resources/core-pin.json",
        r#"{"schema":1,"core_version":"1.0.0","tag":"core-v1.0.0-dryrun","repository":"o/r","targets":{}}"#,
    );
    let o = readiness(d.path());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(!o.status.success(), "{out}");
    assert!(out.contains("FAIL     pin-file"), "{out}");
}

#[test]
fn it_runs_in_a_tree_that_has_nothing_to_report_without_writing_anything() {
    let d = tempfile::tempdir().unwrap();
    put(
        d.path(),
        "Cargo.toml",
        "[workspace.package]\nversion = \"0.0.0\"\n",
    );
    let before: Vec<_> = fs::read_dir(d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    let _ = readiness(d.path());
    let after: Vec<_> = fs::read_dir(d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(before, after);
}
