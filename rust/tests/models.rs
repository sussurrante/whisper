//! The model registry, the model cache and loading by Model ID, through the public API. Every test
//! uses its own scratch cache root: nothing here touches the default cache.
mod support;
use support::*;
use sussurrante_whisper::{ErrorCategory, ErrorGroup, ModelState, Whisper, registry};

fn flat(root: &std::path::Path) -> std::path::PathBuf {
    // The tooling's flat dev cache shares `models/` with the cache layout: its files are no entries.
    let p = root.join("models/ggml-base.bin");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"flat").unwrap();
    p
}

fn whisper(root: &std::path::Path) -> Whisper {
    Whisper::builder().cache_root(root).build()
}

#[test]
fn the_embedded_registry_is_the_specifications() {
    let spec = registry_json();
    let ids: Vec<&str> = spec["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    let ours: Vec<&str> = registry().iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ours, ids);
    assert_eq!(sussurrante_whisper::registry::DEFAULT, spec["default"]);
    let base = registry().iter().find(|m| m.id == "base").unwrap();
    assert_eq!(base.multilingual, Some(true));
    assert_eq!((base.size, base.sha256.as_str()), {
        let (s, h) = entry("base");
        (s, Box::leak(h.into_boxed_str()) as &str)
    });
    let silero = registry().iter().find(|m| m.id == "silero-v6.2.0").unwrap();
    assert_eq!(silero.multilingual, None);
}

#[test]
fn a_registry_model_resolves_to_its_content_pinned_path() {
    let root = scratch("path");
    let (_, sha) = entry("base");
    let models = whisper(&root).models();
    assert_eq!(
        models.path("base").unwrap(),
        root.join("models/base").join(format!("{sha}.bin"))
    );
    assert_eq!(models.cache_root().unwrap(), root);
    let e = models.path("nope").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::UnknownModel);
}

#[test]
fn loading_an_id_that_is_not_in_the_cache_is_model_missing_and_names_the_download() {
    let root = scratch("missing");
    let e = whisper(&root).load("base").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::ModelMissing);
    assert_eq!(e.group(), ErrorGroup::Model);
    assert!(e.message().contains("models().download(\"base\")"), "{e}");
}

#[test]
fn loading_an_unknown_id_is_unknown_model_and_a_file_of_that_name_gets_a_hint() {
    let root = scratch("unknown");
    let e = whisper(&root).load("base.en2").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::UnknownModel);
    let e = whisper(&root).load("Cargo.toml").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::UnknownModel);
    assert!(e.message().contains("./Cargo.toml"), "{e}");
}

#[test]
fn a_vad_model_is_not_a_transcription_model_and_a_nul_byte_is_invalid() {
    let root = scratch("kinds");
    let e = whisper(&root).load("silero-v6.2.0").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::InvalidOptions);
    let e = whisper(&root).load("ba\0se").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::InvalidOptions);
}

#[test]
fn a_cached_file_of_the_wrong_size_is_model_corrupt() {
    let root = scratch("size");
    let (_, sha) = entry("base");
    put(&root, "base", &format!("{sha}.bin"), b"short");
    let e = whisper(&root).load("base").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::ModelCorrupt);
}

#[test]
fn a_cached_file_of_the_right_size_goes_to_the_core_without_a_rehash() {
    // Loading trusts the name and the size (ADR 0003): a sparse file of zeros is not a ggml file, and
    // that is the core's verdict, not a checksum failure.
    let root = scratch("trusted");
    let (size, sha) = entry("base");
    sparse(&root, "base", &format!("{sha}.bin"), size);
    let e = whisper(&root).load("base").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::ModelFormatUnsupported, "{e}");
}

#[test]
fn a_symlink_is_never_a_cache_entry() {
    let root = scratch("symlink");
    let (size, sha) = entry("base");
    let target = sparse(&root, "elsewhere", "x.bin", size);
    let dir = root.join("models/base");
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(&target, dir.join(format!("{sha}.bin"))).unwrap();
    let e = whisper(&root).load("base").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::ModelMissing);
}

#[test]
fn load_default_uses_the_builders_default_model_then_the_registrys() {
    let root = scratch("default");
    let e = whisper(&root).load_default().unwrap_err();
    assert!(e.message().contains("\"base\""), "{e}");
    let e = Whisper::builder()
        .cache_root(&root)
        .default_model("tiny.en")
        .build()
        .load_default()
        .unwrap_err();
    assert_eq!(e.category(), ErrorCategory::ModelMissing);
    assert!(e.message().contains("\"tiny.en\""), "{e}");
}

#[test]
fn list_shows_every_registry_model_then_each_stale_file() {
    let root = scratch("list");
    let (size, sha) = entry("silero-v6.2.0");
    sparse(&root, "silero-v6.2.0", &format!("{sha}.bin"), size);
    put(
        &root,
        "silero-v6.2.0",
        &format!("{}.bin", "0".repeat(64)),
        b"old",
    );
    // Not entries: a loose file (the tooling's flat cache), a non-hash name, a symlink, a current .part.
    flat(&root);
    put(&root, "silero-v6.2.0", "notes.txt", b"x");
    put(&root, "silero-v6.2.0", &format!("{sha}.bin.part"), b"half");
    let list = whisper(&root).models().list().unwrap();
    assert_eq!(list.len(), registry().len() + 1);
    let silero: Vec<_> = list.iter().filter(|s| s.id == "silero-v6.2.0").collect();
    assert_eq!(silero.len(), 2);
    assert_eq!(silero[0].state, ModelState::Present);
    assert_eq!(silero[0].size, Some(size));
    assert_eq!(silero[1].state, ModelState::Stale);
    let base = list.iter().find(|s| s.id == "base").unwrap();
    assert_eq!(base.state, ModelState::Missing);
    assert_eq!(base.path, None);
    assert_eq!(ModelState::Stale.code(), "stale");
}

#[test]
fn list_of_a_root_that_is_a_file_is_cache_unusable() {
    let root = scratch("listfile");
    let file = root.join("f");
    std::fs::write(&file, b"x").unwrap();
    let e = whisper(&file).models().list().unwrap_err();
    assert_eq!(e.category(), ErrorCategory::CacheUnusable);
}

#[test]
fn verify_of_an_absent_model_is_model_missing() {
    let root = scratch("verify-missing");
    let e = whisper(&root).models().verify("silero-v6.2.0").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::ModelMissing);
}

#[test]
#[ignore = "needs the dev cache: cargo xtask core fetch"]
fn verify_removes_a_file_that_fails_and_keeps_one_that_passes() {
    let root = scratch("verify");
    let (_, sha) = entry("silero-v6.2.0");
    let real = real_silero();
    let path = put(&root, "silero-v6.2.0", &format!("{sha}.bin"), &real);
    whisper(&root).models().verify("silero-v6.2.0").unwrap();
    assert!(path.exists());
    let mut bad = real;
    bad[0] ^= 0xff;
    std::fs::write(&path, bad).unwrap();
    let e = whisper(&root).models().verify("silero-v6.2.0").unwrap_err();
    assert_eq!(e.category(), ErrorCategory::VerificationFailed);
    assert!(!path.exists());
}

#[test]
fn prune_removes_stale_entries_and_nothing_current() {
    let root = scratch("prune");
    let (size, sha) = entry("silero-v6.2.0");
    let current = sparse(&root, "silero-v6.2.0", &format!("{sha}.bin"), size);
    let part = put(&root, "silero-v6.2.0", &format!("{sha}.bin.part"), b"half");
    let stale = put(
        &root,
        "silero-v6.2.0",
        &format!("{}.bin", "0".repeat(64)),
        b"old",
    );
    let stale_lock = put(
        &root,
        "silero-v6.2.0",
        &format!("{}.lock", "0".repeat(64)),
        b"",
    );
    let wrong_size = put(&root, "tiny", &format!("{}.bin", entry("tiny").1), b"short");
    let removed_id = put(&root, "gone", &format!("{}.bin", "1".repeat(64)), b"x");
    let flat = flat(&root);
    let removed = whisper(&root).models().prune().unwrap();
    assert!(current.exists() && part.exists() && flat.exists());
    assert!(
        !stale.exists() && !stale_lock.exists() && !wrong_size.exists() && !removed_id.exists()
    );
    assert!(
        !root.join("models/gone").exists(),
        "an emptied directory goes too"
    );
    assert!(removed.iter().any(|p| {
        p.ends_with("0000000000000000000000000000000000000000000000000000000000000000.bin")
    }));
}
