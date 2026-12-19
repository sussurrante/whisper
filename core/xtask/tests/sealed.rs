//! `cargo xtask conformance sealed`: a sealed core version's goldens never change.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn manifest(released: bool) -> String {
    format!(r#"{{"released": {released}}}"#)
}

/// A repo whose `base` commit has core 1.0.0 sealed and core 1.1.0 not.
fn repo() -> (tempfile::TempDir, String) {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    git(r, &["init", "-q", "-b", "main"]);
    write(r, "spec/registry.json", "{}");
    write(
        r,
        "spec/conformance/goldens/1.0.0/t/MANIFEST.json",
        &manifest(true),
    );
    write(r, "spec/conformance/goldens/1.0.0/t/a.json", "old\n");
    write(
        r,
        "spec/conformance/goldens/1.1.0/t/MANIFEST.json",
        &manifest(false),
    );
    write(r, "spec/conformance/goldens/1.1.0/t/a.json", "old\n");
    git(r, &["add", "-A"]);
    git(r, &["commit", "-qm", "base"]);
    let base = git(r, &["rev-parse", "HEAD"]);
    (d, base)
}

fn sealed(r: &Path, base: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .current_dir(r)
        .args(["conformance", "sealed", "--base", base])
        .output()
        .unwrap()
}

fn msg(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned() + &String::from_utf8_lossy(&o.stdout)
}

#[test]
fn unchanged_goldens_and_edits_to_an_unsealed_version_pass() {
    let (d, base) = repo();
    write(d.path(), "spec/conformance/goldens/1.1.0/t/a.json", "new\n");
    write(
        d.path(),
        "spec/conformance/goldens/2.0.0/t/a.json",
        "brand new\n",
    );
    let o = sealed(d.path(), &base);
    assert!(o.status.success(), "{}", msg(&o));
}

#[test]
fn an_edited_added_or_removed_file_in_a_sealed_version_fails() {
    for change in ["edit", "add", "remove", "unseal"] {
        let (d, base) = repo();
        let r = d.path();
        let dir = "spec/conformance/goldens/1.0.0/t";
        match change {
            "edit" => write(r, &format!("{dir}/a.json"), "new\n"),
            "add" => write(r, &format!("{dir}/b.json"), "new\n"),
            "remove" => fs::remove_file(r.join(format!("{dir}/a.json"))).unwrap(),
            _ => write(r, &format!("{dir}/MANIFEST.json"), &manifest(false)),
        }
        git(r, &["add", "-A"]);
        git(r, &["commit", "-qm", change]);
        let o = sealed(r, &base);
        assert!(!o.status.success(), "{change}");
        assert!(msg(&o).contains("1.0.0"), "{change}: {}", msg(&o));
    }
}

#[test]
fn sealing_a_version_in_the_change_is_allowed() {
    let (d, base) = repo();
    write(
        d.path(),
        "spec/conformance/goldens/1.1.0/t/MANIFEST.json",
        &manifest(true),
    );
    let o = sealed(d.path(), &base);
    assert!(o.status.success(), "{}", msg(&o));
}
