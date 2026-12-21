//! `cargo xtask release check-seals`: nothing on main is sealed unless a core release exists
//! for it, and a sealed directory's goldens match their manifest.
mod common;
use common::*;
use std::fs;
use std::process::Command;

const A: &str = "{\"text\":\"ask not\"}\n";

fn repo() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    assert!(Command::new("git")
        .current_dir(d.path())
        .args(["init", "-q", "-b", "main"])
        .status()
        .unwrap()
        .success());
    d
}

fn tag(d: &std::path::Path, name: &str) {
    fs::write(d.join("f"), name).unwrap();
    let g = |a: &[&str]| {
        assert!(Command::new("git")
            .current_dir(d)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "tag.gpgsign=false"
            ])
            .args(a)
            .output()
            .unwrap()
            .status
            .success())
    };
    g(&["add", "-A"]);
    g(&["commit", "-qm", "c"]);
    g(&["tag", name]);
}

fn run(d: &std::path::Path) -> std::process::Output {
    xtask(&[
        "release",
        "check-seals",
        "--goldens-root",
        d.join("goldens").to_str().unwrap(),
        "--git-dir",
        d.to_str().unwrap(),
    ])
}

#[test]
fn unsealed_goldens_pass_whatever_the_tags() {
    let d = repo();
    for t in ["linux-x86_64-v3", "macos-arm64"] {
        goldens(
            &d.path().join("goldens"),
            "0.0.0",
            t,
            false,
            &[("en_clean", A)],
        );
    }
    assert!(run(d.path()).status.success());
}

#[test]
fn a_sealed_core_without_its_release_tag_fails() {
    let d = repo();
    goldens(
        &d.path().join("goldens"),
        "0.1.0",
        "macos-arm64",
        true,
        &[("en_clean", A)],
    );
    let o = run(d.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("core-v0.1.0"), "{}", err(&o));
}

#[test]
fn a_sealed_core_with_its_tag_passes() {
    let d = repo();
    goldens(
        &d.path().join("goldens"),
        "0.1.0",
        "macos-arm64",
        true,
        &[("en_clean", A)],
    );
    tag(d.path(), "core-v0.1.0");
    let o = run(d.path());
    assert!(o.status.success(), "{}", err(&o));
}

#[test]
fn a_dryrun_tag_is_not_a_release() {
    let d = repo();
    goldens(
        &d.path().join("goldens"),
        "0.1.0",
        "macos-arm64",
        true,
        &[("en_clean", A)],
    );
    tag(d.path(), "core-v0.1.0-dryrun");
    assert!(!run(d.path()).status.success());
}

#[test]
fn a_version_sealed_on_some_targets_only_fails() {
    let d = repo();
    let g = d.path().join("goldens");
    goldens(&g, "0.1.0", "macos-arm64", true, &[("en_clean", A)]);
    goldens(&g, "0.1.0", "linux-arm64-v8.2", false, &[("en_clean", A)]);
    tag(d.path(), "core-v0.1.0");
    let o = run(d.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("linux-arm64-v8.2"), "{}", err(&o));
}

#[test]
fn a_sealed_golden_that_no_longer_matches_its_manifest_fails() {
    let d = repo();
    let g = d.path().join("goldens");
    goldens(&g, "0.1.0", "macos-arm64", true, &[("en_clean", A)]);
    fs::write(
        g.join("0.1.0/macos-arm64/en_clean.json"),
        "{\"text\":\"hand edit\"}\n",
    )
    .unwrap();
    tag(d.path(), "core-v0.1.0");
    let o = run(d.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("en_clean"), "{}", err(&o));
}

#[test]
fn allow_untagged_checks_a_scratch_copy_without_the_tag_but_not_the_hashes() {
    let d = repo();
    let g = d.path().join("goldens");
    goldens(&g, "0.1.0", "macos-arm64", true, &[("en_clean", A)]);
    let args = |extra: &[&str]| {
        let mut a = vec![
            "release",
            "check-seals",
            "--goldens-root",
            g.to_str().unwrap(),
            "--git-dir",
            d.path().to_str().unwrap(),
        ];
        a.extend(extra);
        xtask(&a)
    };
    assert!(!args(&[]).status.success());
    assert!(args(&["--allow-untagged"]).status.success());
    fs::write(g.join("0.1.0/macos-arm64/en_clean.json"), "edited\n").unwrap();
    assert!(!args(&["--allow-untagged"]).status.success());
}

#[test]
fn the_scratch_check_does_not_claim_a_release_tag() {
    let d = repo();
    let g = d.path().join("goldens");
    goldens(&g, "0.1.0", "macos-arm64", true, &[("en_clean", A)]);
    let o = xtask(&[
        "release",
        "check-seals",
        "--goldens-root",
        g.to_str().unwrap(),
        "--git-dir",
        d.path().to_str().unwrap(),
        "--allow-untagged",
    ]);
    assert!(o.status.success());
    assert!(
        !out(&o).contains("each with its release tag"),
        "{}",
        out(&o)
    );
    assert!(out(&o).contains("tag not checked"), "{}", out(&o));
}
