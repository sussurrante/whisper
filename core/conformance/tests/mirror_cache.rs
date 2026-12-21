//! `cache_before` / `cache_after` plumbing, against ADR 0003's layout
//! (`models/<id>/<sha256>.bin`, staged as `<sha256>.bin.part`).

use conformance::mirror::{cache, fake};
use serde_json::json;

fn rig() -> (tempfile::TempDir, fake::Fake) {
    let dir = tempfile::tempdir().unwrap();
    let tree = fake::write(dir.path()).unwrap();
    (dir, tree)
}

#[test]
fn part_bytes_is_the_real_files_first_n_bytes_so_a_resume_yields_the_right_hash() {
    let (dir, t) = rig();
    let root = dir.path().join("cache");
    cache::prepare(
        &root,
        &json!({"part_bytes": 1024}),
        &t.registry,
        &t.models_dir,
        "tiny",
    )
    .unwrap();
    let m = &t.models[0];
    let part = root.join(format!("models/tiny/{}.bin.part", m.sha256));
    assert_eq!(std::fs::read(part).unwrap(), &m.bytes[..1024]);
    assert!(!root.join(format!("models/tiny/{}.bin", m.sha256)).exists());
}

#[test]
fn stale_sha_leaves_a_file_under_another_hash_for_the_same_id() {
    let (dir, t) = rig();
    let root = dir.path().join("cache");
    cache::prepare(
        &root,
        &json!({"stale_sha": true}),
        &t.registry,
        &t.models_dir,
        "tiny",
    )
    .unwrap();
    let stale = root.join(format!("models/tiny/{}.bin", "0".repeat(64)));
    assert!(stale.is_file());
}

#[test]
fn root_is_file_makes_the_cache_root_a_regular_file() {
    let (dir, t) = rig();
    let root = dir.path().join("cache");
    std::fs::create_dir_all(root.join("models")).unwrap();
    cache::prepare(
        &root,
        &json!({"root_is_file": true}),
        &t.registry,
        &t.models_dir,
        "tiny",
    )
    .unwrap();
    assert!(root.is_file());
}

#[test]
fn an_unknown_model_or_option_is_an_error() {
    let (dir, t) = rig();
    let root = dir.path().join("cache");
    assert!(cache::prepare(
        &root,
        &json!({"part_bytes": 1}),
        &t.registry,
        &t.models_dir,
        "nope"
    )
    .is_err());
    assert!(cache::prepare(
        &root,
        &json!({"bogus": 1}),
        &t.registry,
        &t.models_dir,
        "tiny"
    )
    .is_err());
}

#[test]
fn check_compares_sizes_and_absences_and_expands_sha256() {
    let (dir, t) = rig();
    let root = dir.path().join("cache");
    let m = &t.models[0];
    std::fs::create_dir_all(root.join("models/tiny")).unwrap();
    std::fs::write(root.join(format!("models/tiny/{}.bin", m.sha256)), &m.bytes).unwrap();
    let ok = json!({
        "models/tiny/{sha256}.bin": m.bytes.len(),
        "models/tiny/{sha256}.bin.part": null,
    });
    assert_eq!(cache::check(&root, &ok, &m.sha256), Vec::<String>::new());
    let bad = json!({
        "models/tiny/{sha256}.bin": 5,
        "models/tiny/{sha256}.bin.part": 0,
        "models/tiny/nothing.bin": 3,
    });
    let problems = cache::check(&root, &bad, &m.sha256);
    assert_eq!(problems.len(), 3, "{problems:?}");
}

#[test]
fn check_rejects_paths_that_escape_the_root() {
    let (dir, t) = rig();
    let problems = cache::check(dir.path(), &json!({"../x": null}), &t.models[0].sha256);
    assert_eq!(problems.len(), 1);
}

#[test]
fn present_is_the_complete_real_file_under_its_final_name_and_corrupt_present_flips_a_byte() {
    let (dir, t) = rig();
    let m = &t.models[0];
    let root = dir.path().join("cache");
    cache::prepare(
        &root,
        &json!({"present": true}),
        &t.registry,
        &t.models_dir,
        "tiny",
    )
    .unwrap();
    let final_file = root.join(format!("models/tiny/{}.bin", m.sha256));
    assert_eq!(std::fs::read(&final_file).unwrap(), m.bytes);

    let root = dir.path().join("cache2");
    cache::prepare(
        &root,
        &json!({"corrupt_present": true}),
        &t.registry,
        &t.models_dir,
        "tiny",
    )
    .unwrap();
    let got = std::fs::read(root.join(format!("models/tiny/{}.bin", m.sha256))).unwrap();
    assert_eq!(got.len(), m.bytes.len(), "a corrupt file keeps its size");
    assert_ne!(got, m.bytes);
    assert_eq!(got[0], m.bytes[0] ^ 0xff);
    assert_eq!(got[1..], m.bytes[1..]);
}

fn core_release(dir: &std::path::Path) -> cache::CoreRelease {
    let unpacked = dir.join("unpacked");
    std::fs::create_dir_all(&unpacked).unwrap();
    std::fs::write(unpacked.join("libsussurrante_whisper.so"), b"library bytes").unwrap();
    std::fs::write(unpacked.join("sussurrante-whisper"), b"cli bytes").unwrap();
    cache::CoreRelease::new(
        "1.2.3",
        "linux-x86_64-v3",
        &unpacked,
        "libsussurrante_whisper.so",
    )
    .unwrap()
}

#[test]
fn core_installed_puts_the_pinned_files_under_core_version_target() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_release(dir.path());
    let root = dir.path().join("cache");
    cache::prepare_core(&root, &json!({"core": "installed"}), &core).unwrap();
    let d = root.join("core/1.2.3/linux-x86_64-v3");
    assert_eq!(
        std::fs::read(d.join("libsussurrante_whisper.so")).unwrap(),
        b"library bytes"
    );
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(d.join("sussurrante-whisper"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o111, 0o111, "the CLI is executable");
}

#[test]
fn core_tampered_library_flips_the_first_byte_of_the_library_only() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_release(dir.path());
    let root = dir.path().join("cache");
    cache::prepare_core(&root, &json!({"core": "tampered_library"}), &core).unwrap();
    let d = root.join("core/1.2.3/linux-x86_64-v3");
    let lib = std::fs::read(d.join("libsussurrante_whisper.so")).unwrap();
    assert_eq!(lib.len(), b"library bytes".len());
    assert_eq!(lib[0], b'l' ^ 0xff);
    assert_eq!(&lib[1..], &b"library bytes"[1..]);
    assert_eq!(
        std::fs::read(d.join("sussurrante-whisper")).unwrap(),
        b"cli bytes"
    );
    // The source the files came from is never altered, whatever the link kind.
    assert_eq!(
        std::fs::read(dir.path().join("unpacked/libsussurrante_whisper.so")).unwrap(),
        b"library bytes"
    );
}

#[test]
fn an_unknown_core_state_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_release(dir.path());
    assert!(
        cache::prepare_core(&dir.path().join("c"), &json!({"core": "haunted"}), &core).is_err()
    );
}

#[test]
fn check_expands_core_placeholders_and_judges_pinned_by_the_hash() {
    let dir = tempfile::tempdir().unwrap();
    let core = core_release(dir.path());
    let root = dir.path().join("cache");
    cache::prepare_core(&root, &json!({"core": "installed"}), &core).unwrap();
    let after = json!({
        "core/{core_version}/{target}/{library}": "pinned",
        "core/{core_version}/{target}/sussurrante-whisper": "pinned",
        "core/{core_version}/{target}/nothing": null,
    });
    assert_eq!(
        cache::check_with(&root, &after, "", Some(&core)),
        Vec::<String>::new()
    );
    // A tampered library has the right size and the wrong hash: only `pinned` notices.
    let tampered = dir.path().join("tampered");
    cache::prepare_core(&tampered, &json!({"core": "tampered_library"}), &core).unwrap();
    let problems = cache::check_with(&tampered, &after, "", Some(&core));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("pinned"), "{problems:?}");
    // `pinned` without a core release to compare with is a problem, not a pass.
    assert_eq!(cache::check_with(&root, &after, "", None).len(), 2);
}
