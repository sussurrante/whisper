//! Shared by the model-backed tests of the library, the CLI and the cdylib.
#![allow(dead_code)]
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PINNED_ENGINE_COMMIT: &str = "96ec4d9823e9d0211944172da35f9f29134af990";

pub fn cache_root() -> PathBuf {
    match std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => PathBuf::from(c),
        None => PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/sussurrante-whisper"),
    }
}

/// The `base` model and the fixture WAV, as `cargo xtask core fetch` leaves them. The
/// model-backed tests are `#[ignore]`d; running them means the files must be there.
pub fn base_model() -> PathBuf {
    must_exist(cache_root().join("models/ggml-base.bin"))
}

/// A second, smaller model for the checks that want two: `cargo xtask core fetch --model tiny`.
pub fn tiny_model() -> PathBuf {
    must_exist(cache_root().join("models/ggml-tiny.bin"))
}

pub fn jfk_wav() -> PathBuf {
    must_exist(cache_root().join("fixtures/jfk.wav"))
}

/// Build a workspace package and return the artifact cargo reports for `target`: the
/// executable, or with `shared` the shared library. (`CARGO_BIN_EXE_*` is not set for this
/// package's tests on the toolchain in use, and the cdylib has no such variable anyway.)
pub fn build_artifact(package: &str, target: &str, shared: bool) -> PathBuf {
    build_artifact_with(package, target, shared, &[])
}

/// The same with extra environment for the build (a build-time knob, a target directory).
pub fn build_artifact_with(
    package: &str,
    target: &str,
    shared: bool,
    env: &[(&str, &str)],
) -> PathBuf {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.env_remove("KMP_DUPLICATE_LIB_OK")
        .envs(env.iter().copied());
    cmd.args(["build", "--locked", "-p", package, "--message-format=json"]);
    if !cfg!(debug_assertions) {
        cmd.arg("--release");
    }
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|m| m["reason"] == "compiler-artifact" && m["target"]["name"] == target)
        .find_map(|m| {
            if shared {
                m["filenames"]
                    .as_array()?
                    .iter()
                    .filter_map(|f| f.as_str())
                    .find(|f| f.ends_with(".so") || f.ends_with(".dylib"))
                    .map(PathBuf::from)
            } else {
                m["executable"].as_str().map(PathBuf::from)
            }
        })
        .unwrap_or_else(|| panic!("cargo reported no artifact for {target}"))
}
fn must_exist(p: PathBuf) -> PathBuf {
    assert!(
        p.exists(),
        "{} is missing: run `cargo xtask core fetch`",
        p.display()
    );
    p
}

fn schemas_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/schemas")
}

/// Validate a document against `spec/schemas/<name>.schema.json` (the #30 schemas).
pub fn validate(schema_name: &str, document: &str) {
    let mut registry = jsonschema::Registry::new();
    let mut schemas = Vec::new();
    for entry in std::fs::read_dir(schemas_dir()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".schema.json") {
            let schema: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            registry = registry
                .add(schema["$id"].as_str().unwrap(), schema.clone())
                .unwrap();
            schemas.push((stem.to_string(), schema));
        }
    }
    let registry = registry.prepare().unwrap();
    let (_, schema) = schemas
        .iter()
        .find(|(n, _)| n == schema_name)
        .expect("schema");
    let validator = jsonschema::options()
        .with_registry(&registry)
        .build(schema)
        .unwrap();
    let doc: Value = serde_json::from_str(document).unwrap();
    let errors: Vec<String> = validator.iter_errors(&doc).map(|e| e.to_string()).collect();
    assert!(
        errors.is_empty(),
        "{schema_name} schema rejects the document:\n{}\n{document}",
        errors.join("\n")
    );
}

/// An envelope split into its raw `result` bytes (never re-serialised) and its `diag`.
pub struct Split {
    pub result: String,
    pub diag: Value,
}

pub fn split(envelope: &str) -> Split {
    #[derive(serde::Deserialize)]
    struct E<'a> {
        ok: bool,
        #[serde(borrow)]
        result: &'a serde_json::value::RawValue,
        diag: Value,
    }
    let e: E = serde_json::from_str(envelope).unwrap();
    assert!(e.ok);
    Split {
        result: e.result.get().to_string(),
        diag: e.diag,
    }
}

/// Diagnostics that legitimately differ between runs and adapters.
pub const RUN_DEPENDENT_DIAG: [&str; 5] =
    ["adapter", "load_ms", "decode_ms", "inference_ms", "core_ms"];

pub fn stable_diag(diag: &Value) -> Value {
    let mut d = diag.clone();
    for k in RUN_DEPENDENT_DIAG {
        d.as_object_mut().unwrap().remove(k);
    }
    d
}

/// The Diagnostics keys in the order they appear in the envelope's bytes.
pub fn diag_key_order(envelope: &str) -> Vec<String> {
    let diag = &envelope[envelope.find(r#""diag":"#).unwrap()..];
    let keys = [
        "adapter",
        "target",
        "core_version",
        "engine_commit",
        "threads",
        "available_cores",
        "load_ms",
        "decode_ms",
        "inference_ms",
        "core_ms",
        "decoder",
        "filtered_segments",
        "warnings",
    ];
    let mut found: Vec<(usize, &str)> = keys
        .iter()
        .map(|k| (diag.find(&format!("\"{k}\":")).expect(k), *k))
        .collect();
    found.sort();
    found.into_iter().map(|(_, k)| k.to_string()).collect()
}
