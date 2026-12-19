//! The core reference driver, observed through its binary.
//! Model-backed tests are `#[ignore]`d; CI runs them with `--include-ignored`.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn driver(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reference_driver"))
        .args(args)
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

/// A scratch spec tree: two golden cases and one error case over the committed fixtures.
fn scratch() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let cases = d.path().join("cases/engine");
    fs::create_dir_all(&cases).unwrap();
    let case = |id: &str, fixture: &str, options: &str, expect: &str| {
        fs::write(
            cases.join(format!("{id}.json")),
            format!(
                r#"{{"id":"{id}","spec":"x","since":"1.0","input":{{"kind":"file","fixture":"{fixture}"}},"options":{options},"expect":{expect}}}"#
            ),
        )
        .unwrap();
    };
    case(
        "short",
        "short_50ms.wav",
        r#"{"model":"base","threads":2}"#,
        r#"{"golden":true}"#,
    );
    case(
        "empty",
        "zero_length.wav",
        r#"{"model":"base","threads":2}"#,
        r#"{"golden":true}"#,
    );
    case(
        "bad_threads",
        "short_50ms.wav",
        r#"{"model":"base","threads":0}"#,
        r#"{"error":"invalid_options"}"#,
    );
    d
}

fn args<'a>(d: &'a Path, extra: &[&'a str], out: &'a str) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "--cases".into(),
        d.join("cases").display().to_string(),
        "--fixtures".into(),
        repo()
            .join("spec/conformance/fixtures")
            .display()
            .to_string(),
        "--registry".into(),
        repo().join("spec/registry.json").display().to_string(),
        "--goldens-root".into(),
        d.join("goldens").display().to_string(),
        "--out".into(),
        d.join(out).display().to_string(),
    ];
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

fn run(d: &Path, extra: &[&str], out: &str) -> Output {
    let a = args(d, extra, out);
    driver(&a.iter().map(String::as_str).collect::<Vec<_>>())
}

fn goldens_dir(d: &Path) -> PathBuf {
    let o = run(d, &["--print-goldens-dir"], "unused.jsonl");
    PathBuf::from(text(&o).trim())
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn the_goldens_directory_is_keyed_by_core_version_and_target() {
    let d = scratch();
    let dir = goldens_dir(d.path());
    assert!(
        dir.ends_with("goldens/0.0.0/linux-x86_64-v3"),
        "{}",
        dir.display()
    );
}

#[test]
fn bless_refuses_a_released_core_versions_goldens() {
    let d = scratch();
    let dir = goldens_dir(d.path());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("MANIFEST.json"), r#"{"released": true}"#).unwrap();
    fs::write(dir.join("short.json"), "keep").unwrap();
    let o = run(d.path(), &["--bless"], "out.jsonl");
    assert!(!o.status.success());
    assert!(text(&o).contains("released"), "{}", text(&o));
    assert_eq!(fs::read(dir.join("short.json")).unwrap(), b"keep");
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn blessing_twice_regenerates_identical_goldens() {
    let d = scratch();
    let o = run(d.path(), &["--bless"], "one.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let dir = goldens_dir(d.path());
    let first = snapshot(&dir);
    let names: Vec<&str> = first.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["MANIFEST.json", "empty.json", "short.json"]);
    let o = run(d.path(), &["--bless"], "two.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(snapshot(&dir), first);
    // A golden is the Transcript only, and holds no Diagnostics.
    let short = String::from_utf8(first[2].1.clone()).unwrap();
    assert!(
        short.starts_with(r#"{"text":"#) && !short.contains("diag"),
        "{short}"
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_driver_output_is_one_line_per_case_and_never_judged() {
    let d = scratch();
    let o = run(d.path(), &[], "out.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let out = fs::read_to_string(d.path().join("out.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let ids: Vec<&str> = lines.iter().map(|l| l["case"].as_str().unwrap()).collect();
    assert_eq!(ids, ["bad_threads", "empty", "short"]);
    assert_eq!(lines[0]["package"], "core");
    assert_eq!(lines[0]["adapter"], "library");
    assert_eq!(lines[0]["envelope"]["error"]["code"], "invalid_options");
    assert_eq!(lines[2]["envelope"]["ok"], true);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_case_the_driver_cannot_run_yet_is_a_loud_failure_not_a_skip() {
    let d = scratch();
    fs::write(
        d.path().join("cases/engine/abort.json"),
        r#"{"id":"abort","spec":"x","since":"1.0","input":{"kind":"file","fixture":"short_50ms.wav"},"options":{"model":"base","threads":2},"requires":["surface:abort"],"expect":{"error":"aborted"}}"#,
    )
    .unwrap();
    let o = run(d.path(), &[], "out.jsonl");
    assert!(!o.status.success());
    assert!(text(&o).contains("abort"), "{}", text(&o));
}
