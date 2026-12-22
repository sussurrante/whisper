//! `cargo xtask core fetch`: put what the Native core build needs into the cache, verified.
//!
//! - the engine (whisper.cpp) source at the commit pinned in `core/whisper-sys/engine.pin`;
//! - LLVM's libomp source tarballs, by the SHA-256s in `core/whisper-sys/libomp.pin`;
//! - the `base` model, its SHA-256 and source from `spec/registry.json`;
//! - the fixture WAV (`jfk.wav`, from the engine's own `samples/`), by pinned SHA-256.
//!
//! Layout under the cache root (`SUSSURRANTE_WHISPER_CACHE_DIR`, default
//! `~/.cache/sussurrante-whisper`): `engine/<commit>/`, `models/<file>`, `fixtures/jfk.wav`.
//! A file gets its final name only once verified.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ENGINE_REMOTE: &str = "https://github.com/ggml-org/whisper.cpp";
/// `base` is what the engine tests load. `silero-v6.2.0` (885 kB) is the small real registry
/// model the model-management cases and tests download through the fake mirror (#43): a cut,
/// a resume or a `slow` transfer of `base` would take minutes.
const MODEL_IDS: &[&str] = &["base", "silero-v6.2.0"];
const FIXTURE: &str = "jfk.wav";
/// `samples/jfk.wav` at the pinned engine commit (a JFK inaugural address excerpt; see the
/// fixture note in docs/support-matrix.md's neighbours: public domain by inference).
const FIXTURE_SHA256: &str = "59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e";

struct Pin {
    commit: String,
}

/// LLVM's libomp source (`core/whisper-sys/libomp.pin`): two release tarballs, kept as
/// tarballs in `<cache>/libomp/<version>/`. `whisper-sys/build.rs` verifies them again and
/// extracts them into its build directory, so nothing here can be tampered with in place.
struct Libomp {
    version: String,
    tarballs: Vec<(String, String)>, // (file name, sha256)
}

struct Model {
    file: String,
    sha256: String,
    url: String,
}

pub fn cache_root() -> Result<PathBuf, String> {
    if let Some(c) = std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        return Ok(PathBuf::from(c));
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join(".cache/sussurrante-whisper"))
}

fn read_pin(root: &Path) -> Result<Pin, String> {
    let path = root.join("core/whisper-sys/engine.pin");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let commit = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == "commit")
        .map(|(_, v)| v.trim().to_string())
        .ok_or("engine.pin has no commit")?;
    Ok(Pin { commit })
}

fn read_libomp(root: &Path) -> Result<Libomp, String> {
    let path = root.join("core/whisper-sys/libomp.pin");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let get = |key: &str| {
        text.lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .map(|(_, v)| v.trim().to_string())
            .ok_or(format!("libomp.pin has no `{key}`"))
    };
    let version = get("version")?;
    Ok(Libomp {
        tarballs: vec![
            (
                format!("openmp-{version}.src.tar.xz"),
                get("openmp_sha256")?,
            ),
            (format!("cmake-{version}.src.tar.xz"), get("cmake_sha256")?),
        ],
        version,
    })
}

fn libomp_url(version: &str, file: &str) -> String {
    format!("https://github.com/llvm/llvm-project/releases/download/llvmorg-{version}/{file}")
}

fn read_model(root: &Path, model_id: &str) -> Result<Model, String> {
    let path = root.join("spec/registry.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let registry: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let m = registry["models"]
        .as_array()
        .and_then(|ms| ms.iter().find(|m| m["id"] == model_id))
        .ok_or_else(|| format!("the registry has no `{model_id}` model"))?;
    let field = |v: &Value| {
        v.as_str()
            .map(String::from)
            .ok_or("malformed registry entry")
    };
    let s = &m["source"];
    Ok(Model {
        file: field(&s["file"])?,
        sha256: field(&m["sha256"])?,
        url: format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            field(&s["repo"])?,
            field(&s["revision"])?,
            field(&s["file"])?
        ),
    })
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|e| e.to_string())?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&o.stderr).trim()
        ))
    }
}

/// `Ok(())` if the engine tree is exactly the pinned commit, otherwise why not.
fn verify_engine(dir: &Path, commit: &str) -> Result<(), String> {
    if !dir.join("include/whisper.h").exists() {
        return Err(format!("engine: no source at {}", dir.display()));
    }
    let head = git(dir, &["rev-parse", "HEAD"]).map_err(|e| format!("engine: {e}"))?;
    if head != commit {
        return Err(format!(
            "engine: {} is at {head}, not the pinned commit {commit}",
            dir.display()
        ));
    }
    if !git(dir, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return Err(format!("engine: {} has local changes", dir.display()));
    }
    Ok(())
}

fn verify_file(what: &str, path: &Path, sha256: &str) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{what}: missing ({})", path.display()));
    }
    let got = sha256_of(path)?;
    if got != sha256 {
        return Err(format!(
            "{what}: sha256 {got} does not match the pinned {sha256} ({})",
            path.display()
        ));
    }
    Ok(())
}

/// Verify everything; one message per problem.
fn problems(root: &Path, cache: &Path, extra: &[String]) -> Result<Vec<String>, String> {
    let (pin, libomp) = (read_pin(root)?, read_libomp(root)?);
    let mut found = Vec::new();
    let mut note = |r: Result<(), String>| {
        if let Err(e) = r {
            found.push(e)
        }
    };
    note(verify_engine(
        &cache.join("engine").join(&pin.commit),
        &pin.commit,
    ));
    for (file, sha) in &libomp.tarballs {
        note(verify_file(
            &format!("libomp {}", libomp.version),
            &cache.join("libomp").join(&libomp.version).join(file),
            sha,
        ));
    }
    for id in MODEL_IDS
        .iter()
        .copied()
        .chain(extra.iter().map(String::as_str))
    {
        let model = read_model(root, id)?;
        note(verify_file(
            &format!("model {id}"),
            &cache.join("models").join(&model.file),
            &model.sha256,
        ));
    }
    note(verify_file(
        &format!("fixture {FIXTURE}"),
        &cache.join("fixtures").join(FIXTURE),
        FIXTURE_SHA256,
    ));
    Ok(found)
}

pub fn run(root: &Path, check_only: bool, extra: &[String]) -> Result<(), String> {
    let cache = cache_root()?;
    if !check_only {
        fetch(root, &cache, extra)?;
    }
    let found = problems(root, &cache, extra)?;
    if found.is_empty() {
        println!(
            "xtask core fetch: engine, libomp, models {} and fixture {FIXTURE} verified under {}",
            MODEL_IDS.join(", "),
            cache.display()
        );
        Ok(())
    } else {
        Err(found.join("\n"))
    }
}

/// Download `url` to `path`, which gets its name only once its SHA-256 is verified.
pub(crate) fn download(url: &str, path: &Path, sha256: &str, what: &str) -> Result<(), String> {
    let part = path.with_extension("part");
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let ok = Command::new("curl")
        .args(CURL_ARGS)
        .arg(&part)
        .arg(url)
        .status()
        .map_err(|e| format!("curl: {e}"))?
        .success();
    if !ok {
        return Err(format!("{what}: download failed ({url})"));
    }
    verify_file(what, &part, sha256).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })?;
    fs::rename(&part, path).map_err(|e| e.to_string())
}

/// https only, also across redirects, the way the downloads are meant to be.
const CURL_ARGS: [&str; 11] = [
    "--proto",
    "=https",
    "--proto-redir",
    "=https",
    "--fail",
    "--silent",
    "--show-error",
    "--location",
    "--retry",
    "3",
    "--output",
];

fn fetch(root: &Path, cache: &Path, extra: &[String]) -> Result<(), String> {
    let pin = read_pin(root)?;

    let engine = cache.join("engine").join(&pin.commit);
    if verify_engine(&engine, &pin.commit).is_err() {
        // A tree we can't trust is re-fetched from scratch, never repaired in place.
        let _ = fs::remove_dir_all(&engine);
        let tmp = engine.with_extension("part");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        git(&tmp, &["init", "-q"])?;
        git(&tmp, &["remote", "add", "origin", ENGINE_REMOTE])?;
        // Fetching by commit (not by tag) means a moved tag can't change the source.
        git(
            &tmp,
            &["fetch", "-q", "--depth", "1", "origin", &pin.commit],
        )?;
        git(&tmp, &["checkout", "-q", "FETCH_HEAD"])?;
        verify_engine(&tmp, &pin.commit)?;
        fs::rename(&tmp, &engine).map_err(|e| e.to_string())?;
    }

    let libomp = read_libomp(root)?;
    for (file, sha) in &libomp.tarballs {
        let path = cache.join("libomp").join(&libomp.version).join(file);
        if verify_file("libomp", &path, sha).is_err() {
            download(&libomp_url(&libomp.version, file), &path, sha, "libomp")?;
        }
    }

    // `--model <id>`: other registry models, for the measurements that need them (#37).
    for id in MODEL_IDS
        .iter()
        .copied()
        .chain(extra.iter().map(String::as_str))
    {
        let model = read_model(root, id)?;
        let model_path = cache.join("models").join(&model.file);
        if verify_file("model", &model_path, &model.sha256).is_err() {
            download(
                &model.url,
                &model_path,
                &model.sha256,
                &format!("model {id}"),
            )?;
        }
    }

    let fixture = cache.join("fixtures").join(FIXTURE);
    if verify_file("fixture", &fixture, FIXTURE_SHA256).is_err() {
        fs::create_dir_all(fixture.parent().unwrap()).map_err(|e| e.to_string())?;
        let part = fixture.with_extension("wav.part");
        fs::copy(engine.join("samples").join(FIXTURE), &part).map_err(|e| e.to_string())?;
        verify_file(&format!("fixture {FIXTURE}"), &part, FIXTURE_SHA256)?;
        fs::rename(&part, &fixture).map_err(|e| e.to_string())?;
    }
    Ok(())
}
