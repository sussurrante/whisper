//! The Model registry (`spec/registry.json`) and its JSON Schema, observed as
//! data through a schema validator, and the drift check, observed through the
//! compiled `cargo xtask` binary.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn spec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec")
}

fn read_json(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {path:?}: {e}"))
}

fn registry() -> Value {
    read_json(&spec_dir().join("registry.json"))
}

fn schema_errors(instance: &Value) -> Vec<String> {
    let schema = read_json(&spec_dir().join("schemas/registry.schema.json"));
    let validator = jsonschema::validator_for(&schema).expect("the schema is a valid schema");
    validator
        .iter_errors(instance)
        .map(|e| e.to_string())
        .collect()
}

fn entry<'a>(registry: &'a Value, id: &str) -> &'a Value {
    registry["models"]
        .as_array()
        .expect("models is a list")
        .iter()
        .find(|m| m["id"] == id)
        .unwrap_or_else(|| panic!("no model `{id}` in the registry"))
}

/// A registry with `entry`'s first model altered by `change`.
fn with_first_model(change: impl FnOnce(&mut Value)) -> Value {
    let mut reg = registry();
    change(&mut reg["models"][0]);
    reg
}

#[test]
fn the_committed_registry_satisfies_its_schema() {
    let errors = schema_errors(&registry());
    assert!(errors.is_empty(), "schema errors: {errors:#?}");
}

#[test]
fn the_schema_rejects_aliases() {
    let reg = with_first_model(|m| m["aliases"] = json!(["small-default"]));
    assert!(!schema_errors(&reg).is_empty(), "an `aliases` field passed");

    let mut reg = registry();
    reg["aliases"] = json!({"latest": "large-v3"});
    assert!(
        !schema_errors(&reg).is_empty(),
        "a top-level `aliases` map passed"
    );
}

#[test]
fn the_schema_rejects_ids_containing_a_slash() {
    for bad in ["openai/base", "./base", "../base", "base/", "/base"] {
        let reg = with_first_model(|m| m["id"] = json!(bad));
        assert!(!schema_errors(&reg).is_empty(), "id `{bad}` passed");
    }
}

#[test]
fn the_schema_rejects_a_default_with_a_slash() {
    let mut reg = registry();
    reg["default"] = json!("x/base");
    assert!(!schema_errors(&reg).is_empty());
}

#[test]
fn the_schema_rejects_malformed_checksums_sizes_and_revisions() {
    type Change = Box<dyn Fn(&mut Value)>;
    let cases: Vec<(&str, Change)> = vec![
        (
            "sha1-length digest",
            Box::new(|m| m["sha256"] = json!("a".repeat(40))),
        ),
        (
            "uppercase digest",
            Box::new(|m| m["sha256"] = json!("A".repeat(64))),
        ),
        ("zero size", Box::new(|m| m["size"] = json!(0))),
        (
            "branch as revision",
            Box::new(|m| m["source"]["revision"] = json!("main")),
        ),
        (
            "unknown kind",
            Box::new(|m| m["kind"] = json!("diarisation")),
        ),
        (
            "unknown family",
            Box::new(|m| m["family"] = json!("parakeet")),
        ),
        ("unknown format", Box::new(|m| m["format"] = json!("gguf"))),
    ];
    for (name, change) in cases {
        let reg = with_first_model(|m| change(m));
        assert!(!schema_errors(&reg).is_empty(), "{name} passed");
    }
}

#[test]
fn the_schema_rejects_missing_fields() {
    for field in [
        "id",
        "kind",
        "family",
        "format",
        "quantisation",
        "multilingual",
        "source",
        "size",
        "sha256",
        "licence",
    ] {
        let reg = with_first_model(|m| {
            m.as_object_mut().unwrap().remove(field);
        });
        assert!(
            !schema_errors(&reg).is_empty(),
            "an entry without `{field}` passed"
        );
    }
}

#[test]
fn the_registry_is_the_full_official_set_with_exact_upstream_ids() {
    let reg = registry();
    let ids: HashSet<&str> = reg["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["kind"] == "transcription")
        .map(|m| m["id"].as_str().unwrap())
        .collect();

    // The 33 `.bin` files of ggerganov/whisper.cpp (ticket 07), irregular
    // quantisation suffixes kept as upstream names them.
    let expected = [
        "tiny",
        "tiny.en",
        "tiny-q5_1",
        "tiny.en-q5_1",
        "tiny-q8_0",
        "tiny.en-q8_0",
        "base",
        "base.en",
        "base-q5_1",
        "base.en-q5_1",
        "base-q8_0",
        "base.en-q8_0",
        "small",
        "small.en",
        "small-q5_1",
        "small.en-q5_1",
        "small-q8_0",
        "small.en-q8_0",
        "medium",
        "medium.en",
        "medium-q5_0",
        "medium.en-q5_0",
        "medium-q8_0",
        "medium.en-q8_0",
        "large-v1",
        "large-v2",
        "large-v2-q5_0",
        "large-v2-q8_0",
        "large-v3",
        "large-v3-q5_0",
        "large-v3-turbo",
        "large-v3-turbo-q5_0",
        "large-v3-turbo-q8_0",
    ];
    let want: HashSet<&str> = expected.into_iter().collect();
    assert_eq!(expected.len(), 33);
    assert_eq!(ids, want);
}

#[test]
fn a_model_id_is_the_upstream_file_name_without_decoration() {
    let reg = registry();
    for m in reg["models"].as_array().unwrap() {
        let id = m["id"].as_str().unwrap();
        let file = m["source"]["file"].as_str().unwrap();
        assert_eq!(
            file,
            format!("ggml-{id}.bin"),
            "id `{id}` does not match file `{file}`"
        );
    }
}

#[test]
fn ids_are_unique() {
    let reg = registry();
    let ids: Vec<&str> = reg["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    let unique: HashSet<&&str> = ids.iter().collect();
    assert_eq!(ids.len(), unique.len());
}

#[test]
fn base_is_the_default_and_is_in_the_registry() {
    let reg = registry();
    assert_eq!(reg["default"], "base");
    assert_eq!(entry(&reg, "base")["kind"], "transcription");
    assert_eq!(reg["schema"], 1);
    assert_eq!(
        entry(&reg, reg["default"].as_str().unwrap())["kind"],
        "transcription"
    );
}

#[test]
fn every_transcription_entry_is_pinned_to_one_hugging_face_commit() {
    let reg = registry();
    for m in reg["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["kind"] == "transcription")
    {
        assert_eq!(m["source"]["repo"], "ggerganov/whisper.cpp");
        assert_eq!(
            m["source"]["revision"],
            "5359861c739e955e79d9a303bcbc70fb988958b1"
        );
    }
}

#[test]
fn sha256_and_size_match_hugging_face_lfs_metadata() {
    // Literal values read from the HF tree API (`lfs.oid`, `lfs.size`) at the
    // pinned revision on 2026-12-19; none come from upstream's SHA-1 list.
    let reg = registry();
    let known = [
        (
            "tiny",
            77_691_713u64,
            "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
        ),
        (
            "base",
            147_951_465,
            "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        ),
        (
            "large-v3-turbo-q5_0",
            574_041_195,
            "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        ),
        (
            "large-v3",
            3_095_033_483,
            "64d182b440b98d5203c4f9bd541544d84c605196c4f7b845dfa11fb23594d1e2",
        ),
    ];
    for (id, size, sha) in known {
        let m = entry(&reg, id);
        assert_eq!(m["size"], size, "size of {id}");
        assert_eq!(m["sha256"], sha, "sha256 of {id}");
    }
}

#[test]
fn english_only_and_quantisation_follow_the_id() {
    let reg = registry();
    assert_eq!(entry(&reg, "tiny.en")["multilingual"], false);
    assert_eq!(entry(&reg, "tiny")["multilingual"], true);
    assert_eq!(entry(&reg, "tiny")["quantisation"], "none");
    assert_eq!(entry(&reg, "medium.en-q5_0")["quantisation"], "q5_0");
    assert_eq!(entry(&reg, "base-q5_1")["quantisation"], "q5_1");
    assert_eq!(entry(&reg, "small-q8_0")["quantisation"], "q8_0");
}

#[test]
fn vad_models_share_the_namespace_and_are_told_apart_by_kind() {
    let reg = registry();
    let v = entry(&reg, "silero-v6.2.0");
    assert_eq!(v["kind"], "vad");
    assert_eq!(v["source"]["repo"], "ggml-org/whisper-vad");
    assert_eq!(v["source"]["file"], "ggml-silero-v6.2.0.bin");
    assert_eq!(v["size"], 885_098);
    assert_eq!(
        v["sha256"],
        "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987"
    );
}

#[test]
fn the_schema_ties_kind_to_family() {
    let cases = [("transcription", "silero"), ("vad", "whisper")];
    for (kind, family) in cases {
        let reg = with_first_model(|m| {
            m["kind"] = json!(kind);
            m["family"] = json!(family);
            if kind == "vad" {
                m.as_object_mut().unwrap().remove("multilingual");
            }
        });
        assert!(!schema_errors(&reg).is_empty(), "{kind}/{family} passed");
    }
}

#[test]
fn multilingual_is_required_for_transcription_and_absent_for_vad() {
    let reg = with_first_model(|m| {
        m.as_object_mut().unwrap().remove("multilingual");
    });
    assert!(
        !schema_errors(&reg).is_empty(),
        "transcription without it passed"
    );

    let mut reg = registry();
    let vad = reg["models"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["kind"] == "vad")
        .unwrap();
    assert!(vad.get("multilingual").is_none(), "VAD entry carries it");
    vad["multilingual"] = json!(true);
    assert!(!schema_errors(&reg).is_empty(), "vad with it passed");
}

#[test]
fn licence_comes_from_the_pinned_card_and_is_mit_throughout() {
    for m in registry()["models"].as_array().unwrap() {
        assert_eq!(m["licence"], "MIT", "{}", m["id"]);
    }
}

// ---- the drift check -------------------------------------------------------

fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .expect("run xtask")
}

/// A scratch repo: `spec/registry.json` plus the given copies.
fn scratch_repo(copies: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let source = fs::read(spec_dir().join("registry.json")).unwrap();
    fs::create_dir_all(dir.path().join("spec")).unwrap();
    fs::write(dir.path().join("spec/registry.json"), &source).unwrap();
    for (path, _) in copies {
        let full = dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, &source).unwrap();
    }
    dir
}

fn check(root: &Path) -> Output {
    xtask(&["registry", "check", "--root", root.to_str().unwrap()])
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn drift_check_passes_when_every_copy_matches_spec() {
    let repo = scratch_repo(&[
        ("php/resources/registry.json", ""),
        ("rust/resources/registry.json", ""),
        ("go/resources/registry.json", ""),
    ]);
    let out = check(repo.path());
    assert!(out.status.success(), "{}", text(&out.stderr));
}

#[test]
fn drift_check_fails_when_a_declared_embed_is_missing() {
    // The PHP package embeds the registry at php/resources/registry.json (#43): a package
    // without its copy ships nothing to resolve a model ID from.
    let repo = scratch_repo(&[]);
    let out = check(repo.path());
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("php/resources/registry.json"), "{err}");
    assert!(err.contains("registry sync"), "{err}");
    // The Go module embeds it at go/resources/registry.json (#63).
    assert!(err.contains("go/resources/registry.json"), "{err}");
}

#[test]
fn registry_sync_creates_a_declared_embed() {
    let repo = scratch_repo(&[]);
    let out = xtask(&["registry", "sync", "--root", repo.path().to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let copy = repo.path().join("php/resources/registry.json");
    assert_eq!(
        fs::read(&copy).unwrap(),
        fs::read(spec_dir().join("registry.json")).unwrap()
    );
    assert!(check(repo.path()).status.success());
}

#[test]
fn drift_check_fails_on_a_modified_copy_and_names_it() {
    let repo = scratch_repo(&[("php/resources/registry.json", "")]);
    let copy = repo.path().join("php/resources/registry.json");
    let modified = fs::read_to_string(&copy)
        .unwrap()
        .replacen("\"base\"", "\"basee\"", 1);
    fs::write(&copy, modified).unwrap();

    let out = check(repo.path());
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("php/resources/registry.json"), "{err}");
}

#[test]
fn drift_check_finds_copies_anywhere_but_build_and_vendor_dirs() {
    let repo = scratch_repo(&[
        ("php/resources/registry.json", ""),
        ("rust/resources/registry.json", ""),
        ("go/resources/registry.json", ""),
        ("rust/whisper/registry.json", ""),
    ]);
    let stale = repo.path().join("rust/whisper/registry.json");
    fs::write(&stale, "{}").unwrap();
    assert!(
        !check(repo.path()).status.success(),
        "a Rust copy was missed"
    );

    fs::remove_file(&stale).unwrap();
    let ignored = repo.path().join("php/vendor/x/registry.json");
    fs::create_dir_all(ignored.parent().unwrap()).unwrap();
    fs::write(&ignored, "{}").unwrap();
    assert!(
        check(repo.path()).status.success(),
        "a vendor/ file counted as a copy"
    );
}

#[test]
fn drift_check_ignores_everything_under_spec() {
    let repo = scratch_repo(&[
        ("php/resources/registry.json", ""),
        ("rust/resources/registry.json", ""),
        ("go/resources/registry.json", ""),
    ]);
    let fixture = repo.path().join("spec/conformance/fixtures/registry.json");
    fs::create_dir_all(fixture.parent().unwrap()).unwrap();
    fs::write(&fixture, "{}").unwrap();
    assert!(check(repo.path()).status.success());
}

#[cfg(unix)]
#[test]
fn drift_check_compares_a_symlinked_copy_by_content() {
    let repo = scratch_repo(&[]);
    let target = repo.path().join("elsewhere.json");
    fs::write(&target, "{}").unwrap();
    let link = repo.path().join("php/resources/registry.json");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(!check(repo.path()).status.success(), "stale symlink passed");
}

#[test]
fn drift_check_fails_when_a_copy_is_missing_its_source() {
    let dir = tempfile::tempdir().unwrap();
    let out = check(dir.path());
    assert!(!out.status.success());
}

#[test]
fn registry_sync_regenerates_copies_from_spec() {
    let repo = scratch_repo(&[("php/resources/registry.json", "")]);
    let copy = repo.path().join("php/resources/registry.json");
    fs::write(&copy, "{}").unwrap();
    let out = xtask(&["registry", "sync", "--root", repo.path().to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(check(repo.path()).status.success());
}
