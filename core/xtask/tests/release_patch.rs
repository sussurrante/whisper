//! `cargo xtask release check-patch`: a core patch reproduces the previous goldens byte for
//! byte; a minor or major needs a signed-off drift report (ADR 0008).
mod common;
use common::*;
use std::fs;

const A: &str = "{\"text\":\"ask not\"}\n";
const B: &str = "{\"text\":\"silence\"}\n";

fn check(root: &std::path::Path, version: &str, drift: &std::path::Path) -> std::process::Output {
    xtask(&[
        "release",
        "check-patch",
        "--version",
        version,
        "--goldens-root",
        root.to_str().unwrap(),
        "--drift-dir",
        drift.to_str().unwrap(),
    ])
}

fn two_targets(root: &std::path::Path, version: &str, released: bool, a: &str) {
    for t in ["linux-x86_64-v3", "macos-arm64"] {
        goldens(
            root,
            version,
            t,
            released,
            &[("en_clean", a), ("silence", B)],
        );
    }
}

#[test]
fn with_no_earlier_sealed_core_there_is_nothing_to_hold_it_to() {
    // The state of main today: 0.0.0 is blessed but never released.
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "0.0.0", false, A);
    let o = check(d.path(), "0.0.0", d.path());
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("no earlier sealed core"), "{}", out(&o));
    // A patch over a core that was never released has no consumers to protect either, and the
    // tool says so rather than passing silently.
    two_targets(d.path(), "0.0.1", false, "{\"text\":\"moved\"}\n");
    let o = check(d.path(), "0.0.1", d.path());
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("never released"), "{}", out(&o));
}

#[test]
fn a_patch_that_reproduces_the_sealed_goldens_passes() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", true, A);
    two_targets(d.path(), "1.0.1", false, A);
    let o = check(d.path(), "1.0.1", d.path());
    assert!(o.status.success(), "{}", err(&o));
    assert!(out(&o).contains("byte for byte"));
}

#[test]
fn a_patch_with_one_changed_byte_fails_and_names_the_golden() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", true, A);
    two_targets(d.path(), "1.0.1", false, A);
    goldens(
        d.path(),
        "1.0.1",
        "macos-arm64",
        false,
        &[("en_clean", "{\"text\":\"ask not!\"}\n"), ("silence", B)],
    );
    let o = check(d.path(), "1.0.1", d.path());
    assert!(!o.status.success());
    let e = err(&o);
    assert!(e.contains("macos-arm64") && e.contains("en_clean"), "{e}");
    assert!(
        !e.contains("linux-x86_64-v3"),
        "only the target that moved: {e}"
    );
}

#[test]
fn a_patch_that_drops_a_golden_or_a_target_fails() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", true, A);
    goldens(
        d.path(),
        "1.0.1",
        "linux-x86_64-v3",
        false,
        &[("en_clean", A)],
    );
    let o = check(d.path(), "1.0.1", d.path());
    assert!(!o.status.success());
    let e = err(&o);
    assert!(e.contains("silence"), "{e}");
    assert!(e.contains("macos-arm64"), "{e}");
}

#[test]
fn a_patch_may_add_cases_but_not_move_the_engine() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", true, A);
    for t in ["linux-x86_64-v3", "macos-arm64"] {
        goldens(
            d.path(),
            "1.0.1",
            t,
            false,
            &[("en_clean", A), ("silence", B), ("new_case", B)],
        );
    }
    assert!(check(d.path(), "1.0.1", d.path()).status.success());
    goldens_with_engine(
        d.path(),
        "1.0.1",
        "macos-arm64",
        false,
        &[("en_clean", A), ("silence", B)],
        &"b".repeat(40),
    );
    let o = check(d.path(), "1.0.1", d.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("engine_commit"), "{}", err(&o));
}

#[test]
fn a_minor_needs_a_signed_off_drift_report() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", true, A);
    two_targets(d.path(), "1.1.0", false, "{\"text\":\"moved\"}\n");
    let drift = tempfile::tempdir().unwrap();
    let o = check(d.path(), "1.1.0", drift.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("1.0.0-to-1.1.0.md"), "{}", err(&o));
    // A report that was generated but not signed off is not enough.
    fs::write(
        drift.path().join("1.0.0-to-1.1.0.md"),
        "# Drift report\n\nSigned off: (pending)\n",
    )
    .unwrap();
    assert!(!check(d.path(), "1.1.0", drift.path()).status.success());
    fs::write(
        drift.path().join("1.0.0-to-1.1.0.md"),
        "# Drift report\n\nSigned off: robertogallea 2027-01-05\n",
    )
    .unwrap();
    assert!(check(d.path(), "1.1.0", drift.path()).status.success());
}

#[test]
fn the_patch_is_held_to_the_highest_sealed_core_of_its_minor() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", true, A);
    two_targets(d.path(), "1.0.1", true, A);
    two_targets(d.path(), "1.0.2", false, "{\"text\":\"moved\"}\n");
    let o = check(d.path(), "1.0.2", d.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("1.0.1"), "{}", err(&o));
}

#[test]
fn a_version_below_an_already_sealed_one_is_refused() {
    let d = tempfile::tempdir().unwrap();
    two_targets(d.path(), "1.0.0", false, A);
    two_targets(d.path(), "1.1.0", true, A);
    let o = check(d.path(), "1.0.0", d.path());
    assert!(!o.status.success(), "{}", out(&o));
    assert!(err(&o).contains("1.1.0"), "{}", err(&o));
    assert!(err(&o).contains("sealed"), "{}", err(&o));
}
