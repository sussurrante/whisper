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

#[test]
fn conformance_rejects_an_unknown_package() {
    let out = xtask(&["conformance", "cobol"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn cargo_xtask_works_from_any_directory_in_the_repo() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for dir in ["", "core", "php", "laravel", "docs"] {
        let out = Command::new(env!("CARGO"))
            .args(["xtask", "--help"])
            .current_dir(repo.join(dir))
            .output()
            .expect("run cargo xtask");
        assert!(out.status.success(), "from `{dir}`: {}", text(&out.stderr));
        assert!(text(&out.stdout).contains("conformance"));
    }
}

#[test]
fn conformance_fixtures_check_passes_on_the_committed_files() {
    let out = xtask(&["conformance", "fixtures", "--check"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
}

#[test]
fn bless_and_seal_are_mutually_exclusive() {
    let out = xtask(&["conformance", "core", "--bless", "--seal"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn conformance_help_lists_core_and_fixtures() {
    let out = xtask(&["conformance", "--help"]);
    let help = text(&out.stdout);
    for name in ["core", "fixtures", "php"] {
        assert!(help.contains(name), "{help}");
    }
}

#[test]
fn check_conflicts_with_bless_and_seal() {
    for other in ["--bless", "--seal"] {
        let out = xtask(&["conformance", "core", "--check", other]);
        assert_eq!(out.status.code(), Some(2), "{other}");
    }
}
