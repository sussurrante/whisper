//! The Rust crate's conformance driver (ADR 0008).
//!
//! Runs the conformance cases through `sussurrante-whisper`'s public API and writes one JSON line
//! per case, unjudged: `cargo xtask conformance rust` runs it and judges the output with the
//! comparator. It is distinct from the core reference driver, which runs over the core crate and
//! is the only tool that writes goldens.
//!
//! rust_driver --cases <dir> --fixtures <dir> [--mirror <url> --cache-roots <dir>] --out <file.jsonl>
//!
//! `manifest.json` is the crate's conformance manifest.
//! - **Models.** A registry ID goes through the crate's own resolution, as in the PHP driver. With
//!   `--mirror` and `--cache-roots` the driver runs every model-management case (`op` download, list,
//!   verify, prune) in the case's own cache root `<cache-roots>/<case id>`, which the tooling
//!   prepared from `cache_before` and judges afterwards, with the settings the case names in its
//!   `env` in the real environment (`HF_ENDPOINT` is `<mirror>/case/<case id>`, `HF_HUB_OFFLINE` and
//!   `HF_TOKEN` are cleared otherwise), so the crate's environment path is the one under test.
//!   Transcription cases use the cache root `<cache-roots>/_shared`, filled by the crate's own
//!   `models().download()` from the same mirror. Without a mirror, a `network:mirror` case is a
//!   reported `environment` skip, and a model ID cannot be resolved.
//! - **Surfaces.** The manifest declares `samples` and `abort`. A samples case reads its WAV
//!   fixture's data chunk as the specification says (`conformance::samples::from_wav`) and hands the
//!   crate `Audio::samples`. A case that requires `surface:abort` runs with an `AbortHandle` that
//!   was tripped before the call, which stops it at the first poll, as the specification's hook
//!   that answers true at its first poll does. The core-install cases are `not_applicable`, the
//!   crate having no core install (and the manifest not declaring it).
use conformance::judge::{Case, load_cases};
use conformance::samples::from_wav;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use sussurrante_whisper::{AbortHandle, Audio, Error, Ffmpeg, Model, Options, Whisper};

const MANIFEST: &str = include_str!("../manifest.json");
const PACKAGE: &str = "rust";
const ADAPTER: &str = "library";

struct Args {
    cases: PathBuf,
    fixtures: PathBuf,
    mirror: Option<String>,
    cache_roots: Option<PathBuf>,
    out: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let (mut cases, mut fixtures, mut out) = (None, None, None);
    let (mut mirror, mut cache_roots) = (None, None);
    while let Some(flag) = it.next() {
        let slot = match flag.as_str() {
            "--cases" => &mut cases,
            "--fixtures" => &mut fixtures,
            "--mirror" => &mut mirror,
            "--cache-roots" => &mut cache_roots,
            "--out" => &mut out,
            other => return Err(format!("unknown argument '{other}'")),
        };
        *slot = Some(PathBuf::from(
            it.next().ok_or_else(|| format!("{flag} needs a value"))?,
        ));
    }
    if mirror.is_some() != cache_roots.is_some() {
        return Err("--mirror and --cache-roots go together".into());
    }
    let need = |v: Option<PathBuf>, name: &str| v.ok_or_else(|| format!("{name} is required"));
    Ok(Args {
        cases: need(cases, "--cases")?,
        fixtures: need(fixtures, "--fixtures")?,
        mirror: mirror.map(|m| m.to_string_lossy().trim_end_matches('/').to_string()),
        cache_roots,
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

/// One model-management case, in the case's own cache root, with the settings the case names read
/// from the real environment (the crate's own path). Returns the wire's operation envelope: `diag`
/// null; `list` `{models}`, `verify` `{id, verified}`, the rest `null`.
fn run_operation(args: &Args, case: &Case) -> Result<String, String> {
    let (mirror, roots) = args
        .mirror
        .as_deref()
        .zip(args.cache_roots.as_deref())
        .ok_or_else(|| format!("case '{}' needs --mirror and --cache-roots", case.id))?;
    let raw = &case.raw;
    let model = raw["options"]["model"].as_str();
    let endpoint = format!("{mirror}/case/{}", case.id);
    let mut env: BTreeMap<String, Option<String>> = BTreeMap::from([
        ("HF_ENDPOINT".into(), Some(endpoint)),
        ("HF_HUB_OFFLINE".into(), None),
        ("HF_TOKEN".into(), None),
    ]);
    for (k, v) in raw["env"].as_object().into_iter().flatten() {
        env.insert(k.clone(), v.as_str().map(String::from));
    }
    for (k, v) in &env {
        // SAFETY: operation cases run before anything starts a thread (see `run`), and this
        // driver is single-threaded until then.
        unsafe {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
    let models = Whisper::builder()
        .cache_root(roots.join(&case.id))
        .build()
        .models();
    let need =
        || model.ok_or_else(|| format!("case '{}': op '{}' needs options.model", case.id, case.op));
    let result = match case.op.as_str() {
        "download" => models.download(need()?, |_, _| {}).map(|()| Value::Null),
        "verify" => models
            .verify(need()?)
            .map(|()| json!({"id": model, "verified": true})),
        "prune" => models.prune().map(|_| Value::Null),
        "list" => models.list().map(|all| {
            json!({"models": all.iter().map(|m| json!({"id": m.id, "state": m.state.code()})).collect::<Vec<_>>()})
        }),
        other => {
            return Err(format!(
                "case '{}': op '{other}' is not implemented in the Rust driver",
                case.id
            ));
        }
    };
    Ok(match result {
        Ok(result) => json!({"ok": true, "result": result, "diag": null}).to_string(),
        Err(e) => error_envelope(&e),
    })
}

/// Models loaded so far, one per (registry ID, external decoder setting): the setting belongs to
/// the client, the model to the client that loaded it.
type Loaded = BTreeMap<(String, String), Model>;

fn run_case(
    args: &Args,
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
            "network:mirror" if args.mirror.is_none() => {
                return Ok(Ran::Skip {
                    kind: "environment",
                    reason: "no fake mirror was given (--mirror)".into(),
                });
            }
            "network:mirror" => {}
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
        return run_operation(args, case).map(Ran::Envelope);
    }
    let input = &raw["input"];
    let kind = input["kind"].as_str().unwrap_or_default();
    if !["file", "buffer", "samples"].contains(&kind) {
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
        // The shared cache holds a model only after the crate downloaded it from the mirror; a
        // registry ID then goes through the crate's own resolution, never a path built here.
        let (mirror, roots) = args
            .mirror
            .as_deref()
            .zip(args.cache_roots.as_deref())
            .ok_or_else(|| {
                format!("model '{model_id}' needs --mirror and --cache-roots: the crate resolves a model ID from its cache")
            })?;
        let shared = roots.join("_shared");
        Whisper::builder()
            .cache_root(&shared)
            .hf_endpoint(mirror)
            .offline(false)
            .build()
            .models()
            .download(model_id, |_, _| {})
            .map_err(|e| {
                format!("downloading '{model_id}' from the mirror: {e} (cargo xtask core fetch)")
            })?;
        let model = Whisper::builder()
            .cache_root(&shared)
            .ffmpeg(ffmpeg)
            .build()
            .load(model_id)
            .map_err(|e| format!("loading '{model_id}': {e}"))?;
        loaded.insert(key.clone(), model);
    }
    let model = loaded.get_mut(&key).expect("loaded above");
    let read = || fs::read(&audio_path).map_err(|e| format!("{}: {e}", audio_path.display()));
    let audio = match kind {
        "buffer" => Audio::bytes(read()?),
        "samples" => Audio::samples(
            from_wav(&read()?)
                .map_err(|e| format!("case '{}': {}: {e}", case.id, audio_path.display()))?,
        ),
        _ => Audio::file(&audio_path),
    };
    // The abort hook of a case that requires it answers true at its first poll.
    if case.requires.iter().any(|t| t == "surface:abort") {
        let handle = AbortHandle::new();
        handle.abort();
        options = options.abort(&handle);
    }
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
    let mut loaded = Loaded::new();
    let cases = load_cases(&args.cases)?;
    // Operation cases first: they set the process environment for the crate to read, which is only
    // sound before any thread exists, and the first model load starts the OpenMP team.
    let mut by_case: BTreeMap<String, String> = BTreeMap::new();
    let (ops, transcriptions): (Vec<&Case>, Vec<&Case>) =
        cases.iter().partition(|c| c.op != "transcribe");
    for case in ops.into_iter().chain(transcriptions) {
        let line = match run_case(&args, &declared, case, &mut loaded)? {
            Ran::Skip { kind, reason } => {
                json!({"case": case.id, "package": PACKAGE, "adapter": ADAPTER, "skipped": kind, "reason": reason}).to_string()
            }
            Ran::Envelope(envelope) => format!(
                r#"{{"case":{},"package":"{PACKAGE}","adapter":"{ADAPTER}","envelope":{envelope}}}"#,
                Value::String(case.id.clone())
            ),
        };
        by_case.insert(case.id.clone(), line);
    }
    let mut lines = String::new();
    for case in &cases {
        lines.push_str(&by_case[&case.id]);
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
/// The crate reads these when it downloads: a conformance run states its own (spec/conformance.md).
const HF_SETTINGS: [&str; 3] = ["HF_ENDPOINT", "HF_HUB_OFFLINE", "HF_TOKEN"];

fn main() -> ExitCode {
    for v in OPENMP_THREAD_CAPS.into_iter().chain(HF_SETTINGS) {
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
