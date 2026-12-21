//! `cargo xtask release apply-seal`: commit the seal the release workflow made, and nothing else.
mod common;
use common::*;
use std::fs;

const A: &str = "{\"text\":\"ask not\"}\n";

/// A bundle as the workflow uploads it: `<target>/MANIFEST.json`, sealed by the reference driver.
fn bundle(from: &std::path::Path, version: &str, target: &str) -> tempfile::TempDir {
    let b = tempfile::tempdir().unwrap();
    let mut m: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(from.join(version).join(target).join("MANIFEST.json")).unwrap(),
    )
    .unwrap();
    m["released"] = true.into();
    fs::create_dir_all(b.path().join(target)).unwrap();
    fs::write(
        b.path().join(target).join("MANIFEST.json"),
        serde_json::to_string_pretty(&m).unwrap() + "\n",
    )
    .unwrap();
    b
}

fn apply(root: &std::path::Path, b: &std::path::Path) -> std::process::Output {
    xtask(&[
        "release",
        "apply-seal",
        "--goldens-root",
        root.to_str().unwrap(),
        "--bundle",
        b.to_str().unwrap(),
    ])
}

#[test]
fn a_sealed_manifest_that_differs_only_in_released_is_applied() {
    let d = tempfile::tempdir().unwrap();
    goldens(d.path(), "0.1.0", "macos-arm64", false, &[("en_clean", A)]);
    let b = bundle(d.path(), "0.1.0", "macos-arm64");
    let o = apply(d.path(), b.path());
    assert!(o.status.success(), "{}", err(&o));
    let m: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(d.path().join("0.1.0/macos-arm64/MANIFEST.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(m["released"], true);
    // The golden itself was not touched.
    assert_eq!(
        fs::read_to_string(d.path().join("0.1.0/macos-arm64/en_clean.json")).unwrap(),
        A
    );
}

#[test]
fn a_bundle_whose_manifest_differs_in_anything_else_is_refused() {
    let d = tempfile::tempdir().unwrap();
    goldens(d.path(), "0.1.0", "macos-arm64", false, &[("en_clean", A)]);
    let b = bundle(d.path(), "0.1.0", "macos-arm64");
    let p = b.path().join("macos-arm64/MANIFEST.json");
    let mut m: serde_json::Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
    m["goldens"]["en_clean"] = "f".repeat(64).into();
    fs::write(&p, serde_json::to_string_pretty(&m).unwrap()).unwrap();
    let o = apply(d.path(), b.path());
    assert!(!o.status.success());
    assert!(err(&o).contains("goldens"), "{}", err(&o));
    // Nothing was written.
    assert!(
        fs::read_to_string(d.path().join("0.1.0/macos-arm64/MANIFEST.json"))
            .unwrap()
            .contains("\"released\": false")
    );
}

#[test]
fn an_already_sealed_directory_is_refused() {
    let d = tempfile::tempdir().unwrap();
    goldens(d.path(), "0.1.0", "macos-arm64", true, &[("en_clean", A)]);
    let b = bundle(d.path(), "0.1.0", "macos-arm64");
    assert!(!apply(d.path(), b.path()).status.success());
}
