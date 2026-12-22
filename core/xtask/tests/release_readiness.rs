//! `cargo xtask release readiness`: read-only, and only a `fail` makes it exit non-zero.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn readiness(root: &Path, cwd: &Path, home: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["release", "readiness", "--offline", "--root"])
        .arg(root)
        .args(extra)
        .current_dir(cwd)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .output()
        .unwrap()
}

fn put(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// Every path under `root` (directories too) to its content.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().display().to_string();
            if p.is_dir() {
                out.insert(format!("{rel}/"), vec![]);
                walk(&p, root, out);
            } else {
                out.insert(rel, fs::read(&p).unwrap());
            }
        }
    }
    let mut m = BTreeMap::new();
    walk(root, root, &mut m);
    m
}

#[test]
fn a_dry_run_pin_is_a_fail_and_a_missing_pin_is_pending() {
    let (d, cwd, home) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    put(
        d.path(),
        "Cargo.toml",
        "[workspace.package]\nversion = \"1.0.0\"\n",
    );
    let o = readiness(d.path(), cwd.path(), home.path(), &[]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("pending  pin-file"), "{out}");
    assert!(out.contains("NOT READY"), "{out}");

    put(
        d.path(),
        "php/resources/core-pin.json",
        r#"{"schema":1,"core_version":"1.0.0","tag":"core-v1.0.0-dryrun","repository":"o/r","targets":{}}"#,
    );
    let o = readiness(d.path(), cwd.path(), home.path(), &[]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(!o.status.success(), "{out}");
    assert!(out.contains("FAIL     pin-file"), "{out}");
}

#[test]
fn it_writes_nothing_to_the_tree_the_working_directory_or_home() {
    let (d, cwd, home) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    put(
        d.path(),
        "Cargo.toml",
        "[workspace.package]\nversion = \"0.0.0\"\n",
    );
    put(d.path(), "php/resources/core-pin.json", "{}");
    put(
        d.path(),
        "spec/conformance/goldens/0.0.0/macos-arm64/MANIFEST.json",
        "{}",
    );
    let before = [
        snapshot(d.path()),
        snapshot(cwd.path()),
        snapshot(home.path()),
    ];
    let _ = readiness(d.path(), cwd.path(), home.path(), &[]);
    let after = [
        snapshot(d.path()),
        snapshot(cwd.path()),
        snapshot(home.path()),
    ];
    assert_eq!(before, after);
}

#[test]
fn a_bad_repo_name_is_refused_before_anything_runs() {
    let (d, cwd, home) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let o = readiness(d.path(), cwd.path(), home.path(), &["--repo", "a/b?x=1"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("--repo"));
}

#[test]
fn a_root_inside_another_repository_does_not_read_that_repository() {
    let (outer, cwd, home) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(outer.path())
            .args(args)
            .output()
            .unwrap()
    };
    if !git(&["init", "-q"]).status.success() {
        return; // no git here: nothing to prove
    }
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "x",
    ]);
    git(&["tag", "core-v9.9.9"]);
    let root = outer.path().join("sub");
    put(
        &root,
        "Cargo.toml",
        "[workspace.package]\nversion = \"0.0.0\"\n",
    );
    let o = readiness(&root, cwd.path(), home.path(), &[]);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("unknown  tags-local"), "{out}");
    assert!(out.contains("not the top of a git work tree"), "{out}");
}
