//! The core reference driver (ADR 0008).
//!
//! A conformance driver for the Native core through the library adapter: it runs every case
//! it can through `sussurrante-whisper-core` and writes the envelopes as JSONL, unjudged. It
//! is also the only tool that writes goldens (`--bless`), so no golden is ever hand-edited.
//!
//! reference_driver --cases <dir> --fixtures <dir> --registry <registry.json>
//!                  --goldens-root <dir> --out <file.jsonl> [--bless | --seal | --check] [--print-goldens-dir]
//!
//! `--check` regenerates the goldens in memory and compares them byte for byte with the
//! committed ones, writing nothing: it works on a sealed core version too, because a core
//! patch must reproduce the sealed goldens exactly.
//!
//! Goldens go to `<goldens-root>/<core-version>/<target>/<case-id>.json` (the Transcript
//! exactly as the core wrote it, one trailing newline) beside a `MANIFEST.json`.
//!
//! The driver exposes the samples surface and the `external_decoder` run parameter. A case it
//! cannot run yet (an operation other than transcribe) is a
//! hard failure, never a skip: a skip would pass a case nobody ran. A case whose environment
//! is unmet (`external_decoder` without ffmpeg installed) is a reported skip; a case that
//! requires `no_external_decoder` runs with `external_decoder: false`.
mod bench;
use conformance::judge::{load_cases, Case};
use serde_json::{json, value::RawValue, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use sussurrante_whisper_core::audio::{external_decoder_available, ExternalDecoder};
use sussurrante_whisper_core::{
    Adapter, AudioInput, Call, Model, CORE_VERSION, ENGINE_COMMIT, TARGET,
};

#[derive(Default)]
struct Args {
    cases: PathBuf,
    fixtures: PathBuf,
    registry: PathBuf,
    goldens_root: PathBuf,
    out: Option<PathBuf>,
    bless: bool,
    seal: bool,
    check: bool,
    print_goldens_dir: bool,
    bench: Option<String>,
    jobs: Option<PathBuf>,
    host: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut val = || {
            it.next()
                .map(PathBuf::from)
                .ok_or(format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "--cases" => a.cases = val()?,
            "--fixtures" => a.fixtures = val()?,
            "--registry" => a.registry = val()?,
            "--goldens-root" => a.goldens_root = val()?,
            "--out" => a.out = Some(val()?),
            "--bless" => a.bless = true,
            "--seal" => a.seal = true,
            "--check" => a.check = true,
            "--print-goldens-dir" => a.print_goldens_dir = true,
            "--bench" => a.bench = Some(val()?.display().to_string()),
            "--jobs" => a.jobs = Some(val()?),
            "--host" => a.host = Some(val()?),
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    Ok(a)
}

fn cache_root() -> PathBuf {
    match std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => PathBuf::from(c),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".cache/sussurrante-whisper"),
    }
}

fn sha256_bytes(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sha256(path: &Path) -> Result<String, String> {
    Ok(sha256_bytes(
        &fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
    ))
}

/// Registry ID -> (file in the model cache, SHA-256 from the registry).
fn registry_model(registry: &Value, id: &str) -> Result<(PathBuf, String), String> {
    let m = registry["models"]
        .as_array()
        .and_then(|ms| ms.iter().find(|m| m["id"] == id))
        .ok_or_else(|| format!("model '{id}' is not in the registry (unknown_model cases belong to the package drivers)"))?;
    let file = m["source"]["file"]
        .as_str()
        .ok_or("registry entry without a file")?;
    Ok((
        cache_root().join("models").join(file),
        m["sha256"].as_str().unwrap_or_default().to_string(),
    ))
}

/// A fixture named by a case: the committed directory first, then the fetched cache
/// (`cargo xtask core fetch` puts `jfk.wav` there; its licence forbids nothing but is not
/// settled, so it is not committed).
fn fixture_path(args: &Args, name: &str) -> Result<PathBuf, String> {
    [
        args.fixtures.join(name),
        cache_root().join("fixtures").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| {
        format!("fixture '{name}' is neither committed nor fetched (cargo xtask core fetch)")
    })
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    if let Some(repeats) = &args.bench {
        // Bench mode (#48) is not conformance: it never judges, never writes a golden.
        for (set, flag) in [
            (args.bless, "--bless"),
            (args.seal, "--seal"),
            (args.check, "--check"),
            (args.print_goldens_dir, "--print-goldens-dir"),
            (!args.cases.as_os_str().is_empty(), "--cases"),
            (!args.fixtures.as_os_str().is_empty(), "--fixtures"),
            (!args.goldens_root.as_os_str().is_empty(), "--goldens-root"),
        ] {
            if set {
                return Err(format!(
                    "--bench and {flag} are exclusive: a benchmark is never a conformance gate"
                ));
            }
        }
        let repeats: u32 = repeats
            .parse()
            .map_err(|_| "--bench takes a repeat count".to_string())?;
        return bench::run(
            &bench::Args {
                repeats,
                jobs: args.jobs.clone().ok_or("--bench needs --jobs")?,
                registry: args.registry.clone(),
                out: args.out.clone().ok_or("--bench needs --out")?,
                host: args.host.clone(),
            },
            registry_model,
        );
    }
    let dir = args.goldens_root.join(CORE_VERSION).join(TARGET);
    if args.print_goldens_dir {
        println!("{}", dir.display());
        return Ok(());
    }
    let manifest_path = dir.join("MANIFEST.json");
    let existing = read_manifest(&dir)?;
    let released = existing.as_ref().is_some_and(|m| m["released"] == true);
    if (args.bless || args.seal) && released {
        return Err(format!(
            "core {CORE_VERSION} is released: its goldens for {TARGET} are immutable ({})",
            dir.display()
        ));
    }
    if (args.seal || args.check) && existing.is_none() {
        return Err(format!(
            "no goldens for core {CORE_VERSION} on {TARGET} at {}",
            dir.display()
        ));
    }
    let registry: Value = serde_json::from_str(
        &fs::read_to_string(&args.registry)
            .map_err(|e| format!("{}: {e}", args.registry.display()))?,
    )
    .map_err(|e| e.to_string())?;

    if args.seal {
        let mut m = existing.expect("checked above");
        m["released"] = Value::Bool(true);
        return write_json(&manifest_path, &m);
    }

    let cases = load_cases(&args.cases)?;
    let mut models: BTreeMap<String, Model> = BTreeMap::new();
    let mut used_models: BTreeMap<String, String> = BTreeMap::new();
    let mut used_fixtures: BTreeMap<String, String> = BTreeMap::new();
    let mut lines = String::new();
    let mut goldens: Vec<(String, String)> = Vec::new();

    for case in &cases {
        let line = match run_case(&args, &registry, case, &mut models, &mut used_models, &mut used_fixtures)? {
            Ran::Skip(reason) => json!({"case": case.id, "package": "core", "adapter": "library", "skipped": "environment", "reason": reason}).to_string(),
            Ran::Envelope(env) => {
                if case.expect.as_ref().is_some_and(|e| e.get("golden").is_some()) {
                    goldens.push((case.id.clone(), result_bytes(&case.id, &env)?));
                }
                format!(
                    r#"{{"case":{},"package":"core","adapter":"library","envelope":{env}}}"#,
                    Value::String(case.id.clone())
                )
            }
        };
        lines.push_str(&line);
        lines.push('\n');
    }
    if let Some(out) = &args.out {
        if let Some(p) = out.parent() {
            fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        fs::write(out, &lines).map_err(|e| format!("{}: {e}", out.display()))?;
    }

    if args.bless || args.check {
        let files: Vec<(String, Vec<u8>)> = goldens
            .iter()
            .map(|(id, b)| (format!("{id}.json"), b.clone().into_bytes()))
            .collect();
        let manifest = json!({
            "core_version": CORE_VERSION,
            "engine_commit": ENGINE_COMMIT,
            "target": TARGET,
            "released": false,
            "models": used_models,
            "fixtures": used_fixtures,
            "goldens": files.iter().map(|(n, b)| (n.trim_end_matches(".json").to_string(), Value::String(sha256_bytes(b)))).collect::<Map<String, Value>>(),
        });
        if args.check {
            return compare_with_disk(&dir, &files, &manifest, &existing.expect("checked above"));
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
            if entry.path().extension().is_some_and(|e| e == "json") {
                fs::remove_file(entry.path()).map_err(|e| e.to_string())?;
            }
        }
        for (name, bytes) in &files {
            fs::write(dir.join(name), bytes).map_err(|e| e.to_string())?;
        }
        write_json(&manifest_path, &manifest)?;
    }
    Ok(())
}

/// The goldens directory, as `Some(manifest)`; `None` when there is nothing there yet. An
/// existing, non-empty directory whose manifest is missing, unparseable or invalid is an
/// error: sealing must never fail open.
fn read_manifest(dir: &Path) -> Result<Option<Value>, String> {
    let Ok(mut entries) = fs::read_dir(dir) else {
        return Ok(None);
    };
    if entries.next().is_none() {
        return Ok(None);
    }
    let path = dir.join("MANIFEST.json");
    let text = fs::read_to_string(&path).map_err(|e| {
        format!(
            "{} exists but its MANIFEST.json is unreadable ({e}): {}",
            dir.display(),
            path.display()
        )
    })?;
    let m: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
    conformance::schemas::check_manifest(&m).map_err(|e| {
        format!(
            "{} is not a valid goldens MANIFEST.json: {e}",
            path.display()
        )
    })?;
    Ok(Some(m))
}

/// Every difference between the regenerated goldens and the committed ones. The manifest is
/// compared on everything but `released`, which the release (not the driver) decides.
fn compare_with_disk(
    dir: &Path,
    files: &[(String, Vec<u8>)],
    manifest: &Value,
    committed: &Value,
) -> Result<(), String> {
    let mut problems = Vec::new();
    for (name, bytes) in files {
        match fs::read(dir.join(name)) {
            Err(_) => problems.push(format!("{name}: missing from {}", dir.display())),
            Ok(on_disk) if on_disk != *bytes => {
                problems.push(format!("{name}: differs from the regenerated golden"))
            }
            Ok(_) => {}
        }
    }
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let n = entry.file_name().to_string_lossy().into_owned();
        if n.ends_with(".json") && n != "MANIFEST.json" && !files.iter().any(|(f, _)| *f == n) {
            problems.push(format!("{n}: a golden no case expects"));
        }
    }
    let strip = |m: &Value| {
        let mut m = m.clone();
        m.as_object_mut().map(|o| o.remove("released"));
        m
    };
    if strip(manifest) != strip(committed) {
        problems.push(
            "MANIFEST.json: differs from the regenerated manifest (ignoring `released`)".into(),
        );
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the committed goldens are not reproduced:\n  {}",
            problems.join("\n  ")
        ))
    }
}

fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    let mut s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    s.push('\n');
    fs::write(path, s).map_err(|e| format!("{}: {e}", path.display()))
}

/// The `result` of a success envelope, byte for byte as the core wrote it, plus a newline.
fn result_bytes(id: &str, envelope: &str) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct E<'a> {
        ok: bool,
        #[serde(borrow)]
        result: Option<&'a RawValue>,
    }
    let e: E = serde_json::from_str(envelope).map_err(|e| e.to_string())?;
    match (e.ok, e.result) {
        (true, Some(r)) => Ok(format!("{}\n", r.get())),
        _ => Err(format!(
            "case '{id}' expects a golden but the core returned {envelope}"
        )),
    }
}

enum Ran {
    Skip(String),
    Envelope(String),
}

fn run_case(
    args: &Args,
    registry: &Value,
    case: &Case,
    models: &mut BTreeMap<String, Model>,
    used_models: &mut BTreeMap<String, String>,
    used_fixtures: &mut BTreeMap<String, String>,
) -> Result<Ran, String> {
    let unsupported = |what: &str| {
        format!(
            "case '{}': {what} is not implemented in the core reference driver yet",
            case.id
        )
    };
    let raw = &case.raw;
    let mut run = raw["run"].as_object().cloned().unwrap_or_default();
    for tag in &case.requires {
        match tag.as_str() {
            // The library adapter has no mirror, FFI or process boundary.
            "adapter:process" | "adapter:ffi" | "network:mirror" => {
                return Ok(Ran::Skip(format!("{tag} is unmet in the library adapter")))
            }
            // Environment: ffmpeg installed (found on PATH, or the case's own location).
            "external_decoder" => {
                let setting = match run.get("external_decoder") {
                    Some(Value::String(p)) => ExternalDecoder::Path(p.into()),
                    _ => ExternalDecoder::Auto,
                };
                if !external_decoder_available(&setting) {
                    return Ok(Ran::Skip(
                        "no external decoder (ffmpeg) is installed".into(),
                    ));
                }
            }
            // Environment: no ffmpeg. The core is told so, whatever is installed, which
            // makes the tag true by construction for this driver.
            "no_external_decoder" => {
                run.entry("external_decoder").or_insert(Value::Bool(false));
            }
            // The core exposes the samples surface and the abort hook (the library takes it
            // directly).
            "surface:samples" | "surface:abort" => {}
            other => return Err(unsupported(&format!("requirement '{other}'"))),
        }
    }
    // Model management belongs to a language package, not the Native core: its cases require
    // `network:mirror`, which the loop above already skipped. Any other op is still loud.
    if case.op != "transcribe" {
        return Err(unsupported(&format!("op '{}'", case.op)));
    }
    let input = &raw["input"];
    let kind = input["kind"].as_str().unwrap_or_default().to_string();
    if !["file", "buffer", "samples"].contains(&kind.as_str()) {
        return Err(unsupported(&format!("input kind '{}'", input["kind"])));
    }
    let audio = match (input["fixture"].as_str(), input["path"].as_str()) {
        (Some(name), _) => {
            let p = fixture_path(args, name)?;
            used_fixtures.insert(name.to_string(), sha256(&p)?);
            p
        }
        (None, Some(p)) => PathBuf::from(p),
        _ => return Err(format!("case '{}' has no input", case.id)),
    };
    let options = raw["options"].as_object().cloned().unwrap_or_else(Map::new);
    let model_id = options
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("case '{}' has no model", case.id))?
        .to_string();
    if !models.contains_key(&model_id) {
        let (path, sha) = registry_model(registry, &model_id)?;
        let actual = sha256(&path)?;
        if actual != sha {
            return Err(format!(
                "model '{model_id}' at {} has SHA-256 {actual}, but the registry says {sha}",
                path.display()
            ));
        }
        let model = Model::load(&path).map_err(|e| {
            format!(
                "loading '{model_id}' from {}: {e} (cargo xtask core fetch)",
                path.display()
            )
        })?;
        used_models.insert(model_id.clone(), sha);
        models.insert(model_id.clone(), model);
    }
    let call = Call {
        adapter: Adapter::Library,
        started: Instant::now(),
        load_ms: None,
    };
    let options_json = serde_json::to_string(&Value::Object(options)).map_err(|e| e.to_string())?;
    // The abort hook is the one run parameter with no wire form. A case that requires
    // `surface:abort` gets a hook that asks to stop at its first poll (conformance.md); every
    // other case gets none.
    let aborts = case.requires.iter().any(|t| t == "surface:abort");
    let stop_at_first_poll = || true;
    let hook: Option<&dyn Fn() -> bool> = aborts.then_some(&stop_at_first_poll);
    let run_json = serde_json::to_string(&Value::Object(run)).map_err(|e| e.to_string())?;
    let read = || fs::read(&audio).map_err(|e| format!("{}: {e}", audio.display()));
    let model = &models[&model_id];
    Ok(Ran::Envelope(match kind.as_str() {
        "file" => model.transcribe_with(
            AudioInput::File(&audio),
            &options_json,
            &run_json,
            hook,
            call,
        ),
        "buffer" => model.transcribe_with(
            AudioInput::Buffer(&read()?),
            &options_json,
            &run_json,
            hook,
            call,
        ),
        _ => {
            let samples = conformance::samples::from_wav(&read()?)
                .map_err(|e| format!("case '{}': {}: {e}", case.id, audio.display()))?;
            model.transcribe_with(
                AudioInput::Samples(&samples),
                &options_json,
                &run_json,
                hook,
                call,
            )
        }
    }))
}

/// A host's OpenMP thread caps would move the engine's output (the Transcript follows the team
/// that ran), and a conformance run states its own `threads`: scrub them, before the runtime
/// reads the environment (spec/conformance.md). The same four names are scrubbed for the PHP
/// driver by `cargo xtask conformance php` and by that driver itself.
const OPENMP_THREAD_CAPS: [&str; 4] = [
    "OMP_THREAD_LIMIT",
    "KMP_ALL_THREADS",
    "KMP_DEVICE_THREAD_LIMIT",
    "OMP_MAX_ACTIVE_LEVELS",
];

fn main() -> ExitCode {
    for v in OPENMP_THREAD_CAPS {
        std::env::remove_var(v);
    }
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("reference_driver: {e}");
            ExitCode::FAILURE
        }
    }
}
