//! `cargo xtask release plan`: what a tag means, and whether it may release this tree.
use std::fs;
use std::process::{Command, Output};

fn plan(dir: &std::path::Path, tag: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["release", "plan", "--tag", tag, "--manifest"])
        .arg(dir.join("Cargo.toml"))
        .output()
        .unwrap()
}

fn tree(version: &str) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    fs::write(
        d.path().join("Cargo.toml"),
        format!("[workspace.package]\nversion = \"{version}\"\nedition = \"2021\"\n"),
    )
    .unwrap();
    d
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn a_release_tag_names_the_workspace_version_and_is_not_a_dry_run() {
    let d = tree("0.1.0");
    let o = plan(d.path(), "core-v0.1.0");
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("version=0.1.0\n"));
    assert!(out(&o).contains("dry_run=false\n"));
}

#[test]
fn a_dryrun_tag_is_a_dry_run_of_the_same_version() {
    let d = tree("0.0.0");
    let o = plan(d.path(), "core-v0.0.0-dryrun");
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("version=0.0.0\n"));
    assert!(out(&o).contains("dry_run=true\n"));
}

#[test]
fn a_tag_that_disagrees_with_the_workspace_version_is_refused() {
    let d = tree("0.1.0");
    let o = plan(d.path(), "core-v0.1.1");
    assert!(!o.status.success());
    assert!(
        err(&o).contains("0.1.1") && err(&o).contains("0.1.0"),
        "{}",
        err(&o)
    );
}

#[test]
fn tags_of_other_packages_and_malformed_tags_are_refused() {
    let d = tree("0.1.0");
    for tag in [
        "php-v0.1.0",
        "core-v0.1",
        "core-v0.1.0-rc1",
        "core-v01.1.0",
        "v0.1.0",
        "core-v0.1.0-dryrun2",
    ] {
        assert!(
            !plan(d.path(), tag).status.success(),
            "{tag} must be refused"
        );
    }
}
