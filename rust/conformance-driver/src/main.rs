//! The Rust crate's conformance driver (ADR 0008).
//!
//! Runs the conformance cases through `sussurrante-whisper`'s public API and writes one JSON line
//! per case, unjudged: `cargo xtask conformance rust` runs it and judges the output with the
//! comparator. It is distinct from the core reference driver, which runs over the core crate and
//! is the only tool that writes goldens.
//!
//! rust_driver --cases <dir> --fixtures <dir> --registry <registry.json> --out <file.jsonl>
//!
//! `manifest.json` is the crate's conformance manifest. Slice limits (#59):
//! - **Models.** The crate resolves no model ID yet (#60), so the driver maps a case's registry ID
//!   to the tooling's flat cache (`SUSSURRANTE_WHISPER_CACHE_DIR/models/<file>`, SHA-256 checked
//!   against the registry, as the reference driver does) and loads it as a Custom model by path.
//!   #60 switches it to `load(<id>)` against a prepared cache root, as the PHP driver does. This
//!   cache is not the crate's model cache and the two are never pointed at each other.
//! - **Model management.** No mirror is given, so every `network:mirror` case (the `models` and
//!   `core-install` groups) is a reported `environment` skip, not a silent one.
//! - **Surfaces.** The manifest declares none yet (#61 adds samples and abort): their cases are
//!   `not_applicable`.
use conformance::judge::{Case, load_cases};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use sussurrante_whisper::{Audio, Error, Ffmpeg, Model, Options, Whisper};

const MANIFEST: &str = include_str!("../manifest.json");
const PACKAGE: &str = "rust";
const ADAPTER: &str = "library";

struct Args {
    cases: PathBuf,
    fixtures: PathBuf,
    registry: PathBuf,
    out: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let (mut cases, mut fixtures, mut registry, mut out) = (None, None, None, None);
    while let Some(flag) = it.next() {
        let slot = match flag.as_str() {
            "--cases" => &mut cases,
            "--fixtures" => &mut fixtures,
            "--registry" => &mut registry,
            "--out" => &mut out,
            other => return Err(format!("unknown argument '{other}'")),
        };
        *slot = Some(PathBuf::from(
            it.next().ok_or_else(|| format!("{flag} needs a value"))?,
        ));
    }
    let need = |v: Option<PathBuf>, name: &str| v.ok_or_else(|| format!("{name} is required"));
    Ok(Args {
        cases: need(cases, "--cases")?,
        fixtures: need(fixtures, "--fixtures")?,
        registry: need(registry, "--registry")?,
        out: need(out, "--out")?,
    })
}

/// The tooling's flat dev cache (`cargo xtask core fetch`), not a model cache.
fn dev_cache() -> PathBuf {
    match std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => PathBuf::from(c),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".cache/sussurrante-whisper"),
    }
}

fn sha256(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Registry ID -> the file in the dev cache, checked against the registry's SHA-256.
fn model_path(registry: &Value, id: &str) -> Result<PathBuf, String> {
    let entry = registry["models"]
        .as_array()
        .and_then(|ms| ms.iter().find(|m| m["id"] == id))
        .ok_or_else(|| format!("model '{id}' is not in the registry"))?;
    let file = entry["source"]["file"]
        .as_str()
        .ok_or("registry entry without a file")?;
    let path = dev_cache().join("models").join(file);
    let expected = entry["sha256"].as_str().unwrap_or_default();
    let actual = sha256(&path).map_err(|e| format!("{e} (cargo xtask core fetch)"))?;
    if actual != expected {
        return Err(format!(
            "model '{id}' at {} has SHA-256 {actual}, but the registry says {expected}",
            path.display()
        ));
    }
    Ok(path)
}

/// A committed fixture first, then the fetched cache (`jfk.wav`).
fn fixture_path(args: &Args, name: &str) -> Result<PathBuf, String> {
    [
        args.fixtures.join(name),
        dev_cache().join("fixtures").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| {
        format!("fixture '{name}' is neither committed nor fetched (cargo xtask core fetch)")
    })
}

/// Whether an external decoder could run: the case's own location, or `ffmpeg` on `PATH`.
fn decoder_available(ffmpeg: &Ffmpeg) -> bool {
    let executable = |p: &Path| {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    match ffmpeg {
        Ffmpeg::Path(p) => executable(p),
        Ffmpeg::Disabled => false,
        _ => std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|d| executable(&d.join("ffmpeg")))
        }),
    }
}

enum Ran {
    Skip {
        kind: &'static str,
        reason: String,
    },
    /// The envelope as JSON text: a probability is an f32, and a detour through `Value` would widen
    /// it to an f64 and change its decimal.
    Envelope(String),
}

fn failure(code: &str, message: impl Into<String>) -> String {
    json!({"ok": false, "error": {"code": code, "message": message.into()}}).to_string()
}

fn error_envelope(e: &Error) -> String {
    failure(e.category().code(), e.message())
}

/// Models loaded so far, one per (registry ID, external decoder setting): the setting belongs to
/// the client, the model to the client that loaded it.
type Loaded = BTreeMap<(String, String), Model>;

fn run_case(
    args: &Args,
    registry: &Value,
    declared: &[String],
    case: &Case,
    loaded: &mut Loaded,
) -> Result<Ran, String> {
    let raw = &case.raw;
    let run = raw["run"].as_object().cloned().unwrap_or_default();
    for key in run.keys() {
        if !["timeout_ms", "external_decoder"].contains(&key.as_str()) {
            return Err(format!(
                "case '{}': run parameter '{key}' is not implemented in the Rust driver",
                case.id
            ));
        }
    }
    // The wire's `external_decoder`: a path, false (off) or absent (auto).
    let mut ffmpeg = match run.get("external_decoder") {
        Some(Value::String(p)) if !p.is_empty() => Ffmpeg::Path(p.into()),
        Some(Value::Bool(false)) => Ffmpeg::Disabled,
        None | Some(Value::Null) => Ffmpeg::Auto,
        // The typed API cannot say it: the wire's `invalid_options`.
        Some(other) => {
            return Ok(Ran::Envelope(failure(
                "invalid_options",
                format!("external_decoder {other} is not a path, false or null"),
            )));
        }
    };
    for tag in &case.requires {
        match tag.as_str() {
            "external_decoder" if !decoder_available(&ffmpeg) => {
                return Ok(Ran::Skip {
                    kind: "environment",
                    reason: "no external decoder (ffmpeg) is installed".into(),
                });
            }
            "external_decoder" => {}
            // The crate is told so, whatever is installed: true by construction.
            "no_external_decoder" => {
                if ffmpeg == Ffmpeg::Auto {
                    ffmpeg = Ffmpeg::Disabled;
                }
            }
            "network:mirror" => {
                return Ok(Ran::Skip {
                    kind: "environment",
                    reason: "no fake mirror: the crate has no model management yet (#60)".into(),
                });
            }
            t if t.starts_with("adapter:") => {
                return Ok(Ran::Skip {
                    kind: "environment",
                    reason: format!("{t} is unmet in the library adapter"),
                });
            }
            t if t.starts_with("surface:") => {
                if !declared.iter().any(|s| s == &t["surface:".len()..]) {
                    return Ok(Ran::Skip {
                        kind: "not_applicable",
                        reason: format!("the Rust crate does not declare {t}"),
                    });
                }
            }
            other => return Err(format!("case '{}': unknown requirement '{other}'", case.id)),
        }
    }
    if case.op != "transcribe" {
        return Err(format!(
            "case '{}': op '{}' is not implemented in the Rust driver yet",
            case.id, case.op
        ));
    }
    let input = &raw["input"];
    let kind = input["kind"].as_str().unwrap_or_default();
    if !["file", "buffer"].contains(&kind) {
        return Err(format!(
            "case '{}': input kind '{kind}' is not implemented in the Rust driver yet",
            case.id
        ));
    }
    let audio_path = match (input["fixture"].as_str(), input["path"].as_str()) {
        (Some(name), _) => fixture_path(args, name)?,
        (None, Some(p)) => PathBuf::from(p),
        _ => return Err(format!("case '{}' has no input", case.id)),
    };
    let case_options = raw["options"].as_object().cloned().unwrap_or_else(Map::new);
    let model_id = case_options
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("case '{}' has no model", case.id))?;

    // A case option the crate has no setter for (ADR 0008: option names are not checked by
    // conformance) is the crate's `invalid_options`: the typed API cannot say it. Same for a value
    // of a type the setter cannot take.
    let mut options = Options::new();
    for (key, value) in &case_options {
        let rejected = |why: &str| {
            Ok(Ran::Envelope(failure(
                "invalid_options",
                format!("option '{key}': {why}"),
            )))
        };
        match (key.as_str(), value) {
            ("model", _) => {}
            ("language", Value::String(s)) => options = options.language(s.as_str()),
            ("prompt", Value::String(s)) => options = options.prompt(s.as_str()),
            ("threads", v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(n) => options = options.threads(n),
                None => return rejected("not a count the crate can take"),
            },
            ("language" | "prompt", _) => return rejected("not a string"),
            _ => return rejected("the crate has no such option"),
        }
    }
    if let Some(ms) = run.get("timeout_ms") {
        let ms = ms
            .as_u64()
            .ok_or_else(|| format!("case '{}': timeout_ms {ms}", case.id))?;
        options = options.timeout(Duration::from_millis(ms));
    }

    let key = (model_id.to_string(), format!("{ffmpeg:?}"));
    if !loaded.contains_key(&key) {
        let path = model_path(registry, model_id)?;
        let model = Whisper::builder()
            .ffmpeg(ffmpeg)
            .build()
            .load(path.to_str().ok_or("model path is not UTF-8")?)
            .map_err(|e| format!("loading '{model_id}': {e} (cargo xtask core fetch)"))?;
        loaded.insert(key.clone(), model);
    }
    let model = loaded.get_mut(&key).expect("loaded above");
    let audio = if kind == "buffer" {
        Audio::bytes(fs::read(&audio_path).map_err(|e| format!("{}: {e}", audio_path.display()))?)
    } else {
        Audio::file(&audio_path)
    };
    Ok(Ran::Envelope(match model.transcribe(audio, &options) {
        Ok(t) => format!(
            r#"{{"ok":true,"result":{},"diag":{}}}"#,
            serde_json::to_string(&t).map_err(|e| e.to_string())?,
            serde_json::to_string(&t.diagnostics).map_err(|e| e.to_string())?,
        ),
        Err(e) => error_envelope(&e),
    }))
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let manifest: Value = serde_json::from_str(MANIFEST).map_err(|e| e.to_string())?;
    let declared: Vec<String> = manifest["surfaces"]
        .as_array()
        .map(|s| {
            s.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let registry: Value = serde_json::from_str(
        &fs::read_to_string(&args.registry)
            .map_err(|e| format!("{}: {e}", args.registry.display()))?,
    )
    .map_err(|e| e.to_string())?;
    let mut loaded = Loaded::new();
    let mut lines = String::new();
    for case in &load_cases(&args.cases)? {
        let line = match run_case(&args, &registry, &declared, case, &mut loaded)? {
            Ran::Skip { kind, reason } => {
                json!({"case": case.id, "package": PACKAGE, "adapter": ADAPTER, "skipped": kind, "reason": reason}).to_string()
            }
            Ran::Envelope(envelope) => format!(
                r#"{{"case":{},"package":"{PACKAGE}","adapter":"{ADAPTER}","envelope":{envelope}}}"#,
                Value::String(case.id.clone())
            ),
        };
        lines.push_str(&line);
        lines.push('\n');
    }
    if let Some(dir) = args.out.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&args.out, lines).map_err(|e| format!("{}: {e}", args.out.display()))
}

/// A host's OpenMP thread caps would move the engine's output, and a conformance run states its own
/// `threads`: drop them before the core's runtime reads the environment (spec/conformance.md).
const OPENMP_THREAD_CAPS: [&str; 4] = [
    "OMP_THREAD_LIMIT",
    "KMP_ALL_THREADS",
    "KMP_DEVICE_THREAD_LIMIT",
    "OMP_MAX_ACTIVE_LEVELS",
];

fn main() -> ExitCode {
    for v in OPENMP_THREAD_CAPS {
        // SAFETY: the first thing `main` does, before any thread exists.
        unsafe { std::env::remove_var(v) };
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rust_driver: {e}");
            ExitCode::FAILURE
        }
    }
}
