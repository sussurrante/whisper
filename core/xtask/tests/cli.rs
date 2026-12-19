//! Behaviour of `cargo xtask`, observed through the compiled binary.

use std::process::{Command, Output};

fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .expect("run xtask")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn help_lists_the_planned_subcommands() {
    let out = xtask(&["--help"]);
    assert!(out.status.success());
    let help = text(&out.stdout);
    for name in ["core", "conformance", "mirror"] {
        assert!(help.contains(name), "--help should list `{name}`:\n{help}");
    }
}

#[test]
fn core_build_is_a_stub_that_fails_loudly() {
    let out = xtask(&["core", "build"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("not implemented"));
}

#[test]
fn conformance_takes_a_package_and_is_a_stub() {
    let out = xtask(&["conformance", "php"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("not implemented"));
}

#[test]
fn conformance_without_a_package_is_a_usage_error() {
    let out = xtask(&["conformance"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn mirror_is_a_stub_that_fails_loudly() {
    let out = xtask(&["mirror"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("not implemented"));
}
