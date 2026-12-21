//! The conformance driver for the shipped CLI itself (`sussurrante-whisper`, the process
//! adapter), so the release workflow can run the cases on the exact release artefact (#40).
//!
//! cli_driver --cli <binary> --cases <dir> --fixtures <dir> --registry <registry.json> --out <file.jsonl>
//!
//! It runs each case as `sussurrante-whisper transcribe --model <path> --options <json>
//! [--run <json>] <file>` and writes the envelope the CLI printed, unjudged, as package `cli`,
//! adapter `process`. The CLI takes a file only and has no abort hook, so `surface:samples`
//! and `surface:abort` cases are reported `not_applicable`; a case that needs the mirror or
//! the FFI adapter is an `environment` skip. A buffer case is written to a file first. Nothing
//! is skipped silently and nothing is run that the CLI cannot do.
use conformance::judge::{load_cases, Case};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[derive(Default)]
struct Args {
    cli: PathBuf,
    cases: PathBuf,
    fixtures: PathBuf,
    registry: PathBuf,
    out: PathBuf,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let v = it
            .next()
            .map(PathBuf::from)
            .ok_or(format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--cli" => a.cli = v,
            "--cases" => a.cases = v,
            "--fixtures" => a.fixtures = v,
            "--registry" => a.registry = v,
            "--out" => a.out = v,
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

/// The same four the other drivers scrub (spec/conformance.md).
const OPENMP_THREAD_CAPS: [&str; 4] = [
    "OMP_THREAD_LIMIT",
    "KMP_ALL_THREADS",
    "KMP_DEVICE_THREAD_LIMIT",
    "OMP_MAX_ACTIVE_LEVELS",
];

fn executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn ffmpeg_available(setting: Option<&str>) -> bool {
    match setting {
        Some(p) => executable(Path::new(p)),
        None => std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).any(|d| executable(&d.join("ffmpeg"))))
            .unwrap_or(false),
    }
}

fn skip(case: &Case, kind: &str, reason: &str) -> String {
    json!({"case": case.id, "package": "cli", "adapter": "process", "skipped": kind, "reason": reason}).to_string()
}

fn model_path(registry: &Value, id: &str) -> Result<PathBuf, String> {
    let file = registry["models"]
        .as_array()
        .and_then(|ms| ms.iter().find(|m| m["id"] == id))
        .and_then(|m| m["source"]["file"].as_str())
        .ok_or_else(|| format!("model '{id}' is not in the registry"))?;
    Ok(cache_root().join("models").join(file))
}

fn fixture(args: &Args, name: &str) -> Result<PathBuf, String> {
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

fn run_case(args: &Args, registry: &Value, scratch: &Path, case: &Case) -> Result<String, String> {
    let raw = &case.raw;
    let mut run = raw["run"].as_object().cloned().unwrap_or_default();
    for tag in &case.requires {
        match tag.as_str() {
            "surface:samples" | "surface:abort" | "surface:core_install" => {
                return Ok(skip(
                    case,
                    "not_applicable",
                    &format!("the CLI takes a file and has no {tag}"),
                ))
            }
            "network:mirror" | "adapter:ffi" => {
                return Ok(skip(
                    case,
                    "environment",
                    &format!("{tag} is unmet in the CLI driver"),
                ))
            }
            "adapter:process" => {}
            "external_decoder" => {
                if !ffmpeg_available(run.get("external_decoder").and_then(Value::as_str)) {
                    return Ok(skip(
                        case,
                        "environment",
                        "no external decoder (ffmpeg) is installed",
                    ));
                }
            }
            "no_external_decoder" => {
                run.entry("external_decoder").or_insert(Value::Bool(false));
            }
            other => {
                return Err(format!(
                    "case '{}': requirement '{other}' is not handled",
                    case.id
                ))
            }
        }
    }
    if case.op != "transcribe" {
        return Err(format!(
            "case '{}': op '{}' is not handled",
            case.id, case.op
        ));
    }
    let input = &raw["input"];
    // A fixture, or a path the case names as it is (`/`, a file that doesn't exist).
    let source = match (input["fixture"].as_str(), input["path"].as_str()) {
        (Some(name), _) => fixture(args, name)?,
        (None, Some(p)) => PathBuf::from(p),
        _ => return Err(format!("case '{}' has no input", case.id)),
    };
    let audio = match input["kind"].as_str() {
        Some("file") => source,
        // The CLI reads a file: the bytes go to one (no extension: it detects by content).
        Some("buffer") if input["fixture"].is_string() => {
            let p = scratch.join(format!("buffer-{}", case.id));
            fs::copy(&source, &p).map_err(|e| e.to_string())?;
            p
        }
        other => {
            return Err(format!(
                "case '{}': input kind {other:?} is not handled",
                case.id
            ))
        }
    };
    let options = raw["options"].as_object().cloned().unwrap_or_else(Map::new);
    let model_id = options
        .get("model")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("case '{}' has no model", case.id))?;
    let model = model_path(registry, model_id)?;
    let mut c = Command::new(&args.cli);
    for v in OPENMP_THREAD_CAPS {
        c.env_remove(v);
    }
    c.arg("transcribe")
        .arg("--model")
        .arg(&model)
        .arg("--options")
        .arg(serde_json::to_string(&Value::Object(options)).map_err(|e| e.to_string())?);
    if !run.is_empty() {
        c.arg("--run")
            .arg(serde_json::to_string(&Value::Object(run)).map_err(|e| e.to_string())?);
    }
    c.arg(&audio);
    let o = c
        .output()
        .map_err(|e| format!("{}: {e}", args.cli.display()))?;
    let stdout = String::from_utf8_lossy(&o.stdout);
    let envelope = stdout.trim();
    // Exit 1 is a failure envelope and 0 a success; anything else (64: usage) has no envelope.
    if serde_json::from_str::<Value>(envelope).is_err()
        || !matches!(o.status.code(), Some(0) | Some(1))
    {
        return Err(format!(
            "case '{}': the CLI exited {:?} without an envelope: {envelope:?} {}",
            case.id,
            o.status.code(),
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    Ok(format!(
        r#"{{"case":{},"package":"cli","adapter":"process","envelope":{envelope}}}"#,
        Value::String(case.id.clone())
    ))
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let registry: Value = serde_json::from_str(
        &fs::read_to_string(&args.registry)
            .map_err(|e| format!("{}: {e}", args.registry.display()))?,
    )
    .map_err(|e| e.to_string())?;
    let scratch = std::env::temp_dir().join(format!("cli-driver-{}", std::process::id()));
    fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let mut lines = String::new();
    let result = load_cases(&args.cases).and_then(|cases| {
        for case in &cases {
            lines.push_str(&run_case(&args, &registry, &scratch, case)?);
            lines.push('\n');
        }
        Ok(())
    });
    let _ = fs::remove_dir_all(&scratch);
    result?;
    if let Some(p) = args.out.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(&args.out, lines).map_err(|e| format!("{}: {e}", args.out.display()))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cli_driver: {e}");
            ExitCode::FAILURE
        }
    }
}
