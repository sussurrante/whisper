//! `cargo xtask conformance`: the core reference driver plus the comparator, and the
//! generated fixtures. `php` runs the PHP SDK's conformance driver (#34).
//!
//! `core` builds and runs the reference driver (which needs the engine, the `base` model and
//! the fixture: `cargo xtask core fetch`), then judges its JSONL with the comparator library
//! in this process. `core --bless` is the only way a golden is written: the driver writes
//! it, and the comparator then judges the fresh output against it.

use conformance::judge::{judge, judge_with, load_cases, Evidence};
use conformance::mirror::{cache, Config, Mirror};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn spec_dir(root: &Path) -> PathBuf {
    root.join("spec/conformance")
}

pub fn fixtures(check: bool) -> Result<(), String> {
    let root = crate::root::find_root()?;
    let dir = spec_dir(&root).join("fixtures");
    let mut stale = Vec::new();
    for (name, bytes) in conformance::fixtures::generate() {
        let path = dir.join(&name);
        if fs::read(&path).ok().as_deref() == Some(&bytes[..]) {
            continue;
        }
        if check {
            stale.push(name);
        } else {
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("wrote {}", path.display());
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "stale or missing fixtures: {stale:?}; run `cargo xtask conformance fixtures`"
        ))
    }
}

/// A host's OpenMP thread caps change the engine's output: no conformance driver gets them
/// (spec/conformance.md).
const OPENMP_THREAD_CAPS: [&str; 4] = [
    "OMP_THREAD_LIMIT",
    "KMP_ALL_THREADS",
    "KMP_DEVICE_THREAD_LIMIT",
    "OMP_MAX_ACTIVE_LEVELS",
];

fn scrub_openmp(c: &mut Command) {
    for v in OPENMP_THREAD_CAPS {
        c.env_remove(v);
    }
}

/// The driver's command line. `SUSSURRANTE_WHISPER_DRIVER` names a prebuilt driver binary to run
/// instead of `cargo run` (CI builds it in the `manylinux_2_28` container, #38).
fn driver(root: &Path, extra: &[&str]) -> Command {
    let prebuilt = std::env::var_os("SUSSURRANTE_WHISPER_DRIVER");
    let mut c = match &prebuilt {
        Some(bin) => Command::new(bin),
        None => Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())),
    };
    scrub_openmp(&mut c);
    c.current_dir(root);
    if prebuilt.is_none() {
        c.args([
            "run",
            "--locked",
            "--quiet",
            "-p",
            "sussurrante-whisper-reference-driver",
            "--",
        ]);
    }
    c.arg("--cases")
        .arg(spec_dir(root).join("cases"))
        .arg("--fixtures")
        .arg(spec_dir(root).join("fixtures"))
        .arg("--registry")
        .arg(root.join("spec/registry.json"))
        .arg("--goldens-root")
        .arg(spec_dir(root).join("goldens"))
        .args(extra);
    c
}

pub fn core(bless: bool, check: bool, seal: bool) -> Result<(), String> {
    let root = crate::root::find_root()?;
    let out = root.join("target/conformance/core.jsonl");
    let out_s = out.display().to_string();
    let run = |mut c: Command| -> Result<std::process::Output, String> {
        let program = c.get_program().to_string_lossy().into_owned();
        let o = c.output().map_err(|e| format!("{program}: {e}"))?;
        eprint!("{}", String::from_utf8_lossy(&o.stderr));
        o.status
            .success()
            .then_some(o)
            .ok_or_else(|| "the reference driver failed".to_string())
    };
    if seal {
        run(driver(&root, &["--seal"]))?;
        println!("sealed");
        return Ok(());
    }
    let mut args = vec!["--out", out_s.as_str()];
    if bless {
        args.push("--bless");
    }
    if check {
        args.push("--check");
    }
    run(driver(&root, &args))?;
    let dir = run(driver(&root, &["--print-goldens-dir"]))?;
    let goldens = PathBuf::from(String::from_utf8_lossy(&dir.stdout).trim());
    let cases = load_cases(&spec_dir(&root).join("cases"))?;
    let lines = fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let report = judge(&cases, &goldens, "core", &lines);
    print!("{}", report.render());
    if report.failures() == 0 {
        Ok(())
    } else {
        Err(format!("{} case(s) failed", report.failures()))
    }
}

/// A core version whose manifest says `released: true` on the base commit is immutable: no
/// file under its goldens directory may differ from the base, in the working tree. Sealing a
/// version (flipping `released` in this change) is allowed, because it was not sealed on the
/// base.
pub fn sealed(base: Option<String>) -> Result<(), String> {
    let root = crate::root::find_root()?;
    let git = |args: &[&str]| -> Result<String, String> {
        let o = Command::new("git")
            .current_dir(&root)
            .args(args)
            .output()
            .map_err(|e| format!("git: {e}"))?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            Err(format!(
                "git {args:?}: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            ))
        }
    };
    let base = match base {
        Some(b) => b,
        None => git(&["merge-base", "HEAD", "origin/main"])?
            .trim()
            .to_string(),
    };
    let tree = git(&[
        "ls-tree",
        "-r",
        "--name-only",
        &base,
        "--",
        "spec/conformance/goldens",
    ])?;
    let mut problems = Vec::new();
    let mut sealed_dirs = 0;
    for path in tree.lines().filter(|p| p.ends_with("/MANIFEST.json")) {
        let manifest: serde_json::Value =
            serde_json::from_str(&git(&["show", &format!("{base}:{path}")])?)
                .map_err(|e| format!("{base}:{path}: {e}"))?;
        if manifest["released"] != true {
            continue;
        }
        sealed_dirs += 1;
        let dir = path.trim_end_matches("MANIFEST.json");
        let changed = git(&["diff", "--name-status", &base, "--", dir])?;
        let untracked = git(&["ls-files", "--others", "--exclude-standard", "--", dir])?;
        for line in changed.lines().chain(untracked.lines().map(|l| l.trim())) {
            problems.push(format!("{dir}: {line}"));
        }
    }
    if problems.is_empty() {
        println!(
            "sealed goldens unchanged ({sealed_dirs} sealed director{})",
            if sealed_dirs == 1 { "y" } else { "ies" }
        );
        Ok(())
    } else {
        Err(format!(
            "goldens of a released core version changed since {base} (they are immutable):\n  {}",
            problems.join("\n  ")
        ))
    }
}

/// What a package's conformance run with the fake mirror needs, made the one way (#34, #42, #62): the
/// core is not released, so the run makes its own release (#42): the built cdylib and CLI are packed as
/// the target's shared archive, a pin file is generated from it with the release tooling, and the fake
/// mirror serves the archive. Each model-management and core-install case gets its own cache root,
/// prepared from `cache_before` here with the one implementation (`mirror::cache::prepare`), and judged
/// from `cache_after` afterwards; the driver is only told where the roots are.
struct MirrorRun {
    release: crate::release::ConformanceRelease,
    core: cache::CoreRelease,
    cases: Vec<conformance::judge::Case>,
    registry: PathBuf,
    roots: PathBuf,
    mirror: Mirror,
}

fn mirror_run(root: &Path, lib_dir: &Path, tag: &str) -> Result<MirrorRun, String> {
    let release = crate::release::conformance_release(
        lib_dir,
        &root.join(format!("target/conformance/{tag}-core")),
        None,
    )?;
    let library = ["libsussurrante_whisper.so", "libsussurrante_whisper.dylib"]
        .into_iter()
        .find(|n| lib_dir.join(n).is_file())
        .ok_or("no cdylib in the core directory")?;
    let core = cache::CoreRelease::new(&release.version, &release.target, lib_dir, library)?;
    let cases = load_cases(&spec_dir(root).join("cases"))?;
    let registry = root.join("spec/registry.json");

    // The fake mirror, in this process, serving the model files `cargo xtask core fetch` cached.
    let models_dir = crate::fetch::cache_root()?.join("models");
    let roots = root.join(format!("target/conformance/{tag}-cache-roots"));
    let _ = fs::remove_dir_all(&roots);
    fs::create_dir_all(&roots).map_err(|e| e.to_string())?;
    for case in cases.iter() {
        if let Some(before) = case.raw.get("cache_before") {
            cache::prepare_core(&roots.join(&case.id), before, &core)
                .map_err(|e| format!("case '{}': cache_before.core: {e}", case.id))?;
        }
    }
    for case in cases
        .iter()
        .filter(|c| c.op != "transcribe" || c.raw.get("cache_before").is_some())
    {
        if let Some(before) = case.raw.get("cache_before") {
            let model = case.raw["options"]["model"].as_str().unwrap_or_default();
            cache::prepare(&roots.join(&case.id), before, &registry, &models_dir, model)
                .map_err(|e| format!("case '{}': cache_before: {e}", case.id))?;
        }
    }
    let mut config = Config::new(&registry, &models_dir);
    config.cases_dir = Some(spec_dir(root).join("cases"));
    config.core_dir = Some(release.core_dir.clone());
    let mirror = Mirror::start(config)?;
    let (have, total) = mirror.available();
    if have < total {
        eprintln!("mirror: serving {have} of {total} registry files; the rest answer 404 (cargo xtask core fetch)");
    }
    Ok(MirrorRun {
        release,
        core,
        cases,
        registry,
        roots,
        mirror,
    })
}

/// `conformance php`: build the cdylib (dev profile, the one the goldens came from), run the PHP
/// SDK's conformance driver over the FFI adapter, then judge its JSONL with the comparator
/// against the core's goldens. `PHP` names the binary (the FFI adapter needs ext-ffi; default
/// `php`). With `adapter` `process` the driver runs the same cases through the process adapter
/// (#44), which execs the pinned CLI and needs no ext-ffi, into `php-process.jsonl`: the two runs'
/// JSONL files are compared case for case by `php/tests/conformance/adapters_agree.php`.
/// The core is not released, so the run makes its own release (#42): the built cdylib and CLI
/// are packed as the target's shared archive, a pin file is generated from it with the release
/// tooling, and the fake mirror serves the archive. The driver gets the pin
/// (`--core-pin`, handed to the SDK in process: it has no production override) and `SUSSURRANTE_WHISPER_CORE_DIR` (verified against the pin
/// like any override) for the transcription cases; the core-install cases install from the
/// mirror into their own cache root.
///
/// With `core_dir` (the release workflow, #40) nothing is built: the cdylib in that directory,
/// the one unpacked from the shared archive, is what the driver loads, and the goldens
/// directory is the one the archive's own CLI reports (`info`).
pub fn php(core_dir: Option<PathBuf>, adapter: &str) -> Result<(), String> {
    let root = crate::root::find_root()?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    if core_dir.is_none() {
        let status = Command::new(&cargo)
            .current_dir(&root)
            .args([
                "build",
                "--locked",
                "-p",
                "sussurrante-whisper-cdylib",
                "-p",
                "sussurrante-whisper-cli",
            ])
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("building the cdylib failed".into());
        }
    }
    let lib_dir = core_dir
        .clone()
        .unwrap_or_else(|| root.join("target/debug"));
    let php_dir = root.join("php");
    if !php_dir.join("vendor/autoload.php").is_file() {
        return Err("php/vendor is missing: run `composer install` in php/".into());
    }
    let manifest_path = php_dir.join("tests/conformance/manifest.json");
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path)
            .map_err(|e| format!("{}: {e}", manifest_path.display()))?,
    )
    .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    // The conformance manifest (not the goldens' MANIFEST.json), against its schema.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../spec/schemas/manifest.schema.json"))
            .map_err(|e| e.to_string())?;
    let validator = jsonschema::validator_for(&schema).map_err(|e| e.to_string())?;
    if let Some(e) = validator.iter_errors(&manifest).next() {
        return Err(format!("{}: {e}", manifest_path.display()));
    }

    let out = root.join(if adapter == "ffi" {
        "target/conformance/php.jsonl".to_string()
    } else {
        format!("target/conformance/php-{adapter}.jsonl")
    });
    let MirrorRun {
        release,
        core,
        cases,
        registry,
        roots,
        mirror,
    } = mirror_run(&root, &lib_dir, "php")?;

    let php = std::env::var_os("PHP").unwrap_or_else(|| "php".into());
    let mut php_cmd = Command::new(&php);
    scrub_openmp(&mut php_cmd);
    let status = php_cmd
        .current_dir(&root)
        .env("SUSSURRANTE_WHISPER_CORE_DIR", &lib_dir)
        .arg(php_dir.join("tests/conformance/driver.php"))
        .arg("--cases")
        .arg(spec_dir(&root).join("cases"))
        .arg("--fixtures")
        .arg(spec_dir(&root).join("fixtures"))
        .arg("--mirror")
        .arg(format!("http://{}", mirror.addr()))
        .arg("--cache-roots")
        .arg(&roots)
        .arg("--core-pin")
        .arg(&release.pin)
        .arg("--adapter")
        .arg(adapter)
        .arg("--out")
        .arg(&out)
        .status()
        .map_err(|e| format!("{}: {e}", php.to_string_lossy()))?;
    if !status.success() {
        return Err(
            "the PHP conformance driver failed (the ffi adapter needs ext-ffi; set PHP to a binary that has it)"
                .into(),
        );
    }
    let goldens = match &core_dir {
        Some(d) => artefact_goldens(&root, &d.join("sussurrante-whisper"))?,
        None => {
            let dir = driver(&root, &["--print-goldens-dir"])
                .output()
                .map_err(|e| e.to_string())?;
            if !dir.status.success() {
                return Err("the reference driver could not name the goldens directory".into());
            }
            PathBuf::from(String::from_utf8_lossy(&dir.stdout).trim())
        }
    };
    let lines = fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let evidence = Evidence {
        registry,
        cache_roots: roots,
        mirror_log: mirror.log(),
        core: Some(core),
    };
    let report = judge_with(&cases, &goldens, "php", &lines, Some(&evidence));
    print!("{}", report.render());
    if report.failures() == 0 {
        Ok(())
    } else {
        Err(format!("{} case(s) failed", report.failures()))
    }
}

/// `conformance go`: build the cdylib (dev profile, the one the goldens came from) and the CLI, build
/// the Go module's conformance driver (`go/conformance-driver`, its own module: it goes through the
/// public API only) with `CGO_ENABLED=0` (the module has no cgo), run it over the FFI adapter and judge
/// its JSONL with the comparator against the core's goldens (#62). `GO` names the binary (the module
/// needs Go 1.26 or newer; default `go`); `SUSSURRANTE_WHISPER_GO_DRIVER` names a prebuilt driver to run
/// instead of building one.
///
/// The core is not released, so the run makes its own release as `conformance php` does (`mirror_run`):
/// the transcription cases load the built cdylib from `--core-dir`, checked against that release's pin
/// (a Go module has no production override of its pin: the driver names it through
/// `SUSSURRANTE_WHISPER_TEST_PIN`, which is honoured only for a file under the temp directory, so the
/// pin is copied there), and the core-install cases install from the mirror into their own cache root.
/// The driver downloads each model it transcribes with from the mirror into a shared cache root and loads
/// it by its ID (the module's own resolution), runs the `models` cases against the mirror in a cache root
/// each, and declares all three optional surfaces (#63). Its abort cases run with a context that has
/// ended, which the module reports before any native call; the hook is the module's own test.
pub fn go() -> Result<(), String> {
    let root = crate::root::find_root()?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(&cargo)
        .current_dir(&root)
        .args([
            "build",
            "--locked",
            "-p",
            "sussurrante-whisper-cdylib",
            "-p",
            "sussurrante-whisper-cli",
        ])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("building the cdylib failed".into());
    }
    let lib_dir = root.join("target/debug");
    let manifest_path = root.join("go/conformance-driver/manifest.json");
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path)
            .map_err(|e| format!("{}: {e}", manifest_path.display()))?,
    )
    .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    // The conformance manifest (not the goldens' MANIFEST.json), against its schema.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../spec/schemas/manifest.schema.json"))
            .map_err(|e| e.to_string())?;
    let validator = jsonschema::validator_for(&schema).map_err(|e| e.to_string())?;
    if let Some(e) = validator.iter_errors(&manifest).next() {
        return Err(format!("{}: {e}", manifest_path.display()));
    }

    let driver_bin = match std::env::var_os("SUSSURRANTE_WHISPER_GO_DRIVER") {
        Some(bin) => PathBuf::from(bin),
        None => {
            let bin = root.join("target/conformance/go-driver");
            fs::create_dir_all(bin.parent().expect("a parent")).map_err(|e| e.to_string())?;
            let go = std::env::var_os("GO").unwrap_or_else(|| "go".into());
            let status = Command::new(&go)
                .current_dir(root.join("go/conformance-driver"))
                .env("CGO_ENABLED", "0")
                .args(["build", "-o"])
                .arg(&bin)
                .arg(".")
                .status()
                .map_err(|e| {
                    format!(
                        "{}: {e} (the Go module needs Go 1.26 or newer; set GO)",
                        go.to_string_lossy()
                    )
                })?;
            if !status.success() {
                return Err("building the Go conformance driver failed".into());
            }
            bin
        }
    };

    let MirrorRun {
        release,
        core,
        cases,
        registry,
        roots,
        mirror,
    } = mirror_run(&root, &lib_dir, "go")?;
    // The pin, where the module honours a test pin: under the system temp directory.
    let pin_dir =
        std::env::temp_dir().join(format!("whisper-go-conformance-{}", std::process::id()));
    fs::create_dir_all(&pin_dir).map_err(|e| e.to_string())?;
    let pin = pin_dir.join("core-pin.json");
    fs::copy(&release.pin, &pin).map_err(|e| format!("{}: {e}", release.pin.display()))?;

    let out = root.join("target/conformance/go.jsonl");
    let mut c = Command::new(&driver_bin);
    scrub_openmp(&mut c);
    let status = c
        .current_dir(&root)
        .env("SUSSURRANTE_WHISPER_TEST_PIN", &pin)
        .env_remove("SUSSURRANTE_WHISPER_CORE_DIR")
        .env_remove("SUSSURRANTE_WHISPER_MIRROR")
        .arg("--cases")
        .arg(spec_dir(&root).join("cases"))
        .arg("--fixtures")
        .arg(spec_dir(&root).join("fixtures"))
        .arg("--registry")
        .arg(&registry)
        .arg("--core-dir")
        .arg(&lib_dir)
        .arg("--mirror")
        .arg(format!("http://{}", mirror.addr()))
        .arg("--cache-roots")
        .arg(&roots)
        .arg("--out")
        .arg(&out)
        .status()
        .map_err(|e| format!("{}: {e}", driver_bin.display()));
    let _ = fs::remove_dir_all(&pin_dir);
    if !status?.success() {
        return Err("the Go conformance driver failed".into());
    }
    let dir = driver(&root, &["--print-goldens-dir"])
        .output()
        .map_err(|e| e.to_string())?;
    if !dir.status.success() {
        return Err("the reference driver could not name the goldens directory".into());
    }
    let goldens = PathBuf::from(String::from_utf8_lossy(&dir.stdout).trim());
    let lines = fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let evidence = Evidence {
        registry,
        cache_roots: roots,
        mirror_log: mirror.log(),
        core: Some(core),
    };
    let report = judge_with(&cases, &goldens, "go", &lines, Some(&evidence));
    print!("{}", report.render());
    if report.failures() == 0 {
        Ok(())
    } else {
        Err(format!("{} case(s) failed", report.failures()))
    }
}

/// The goldens directory of the Native core a CLI binary is: its own `info` names the core
/// version and the target, so the release workflow judges an artefact by what it says it is,
/// with no reference driver (and so no engine build) involved.
fn artefact_goldens(root: &Path, cli: &Path) -> Result<PathBuf, String> {
    let o = Command::new(cli)
        .arg("info")
        .output()
        .map_err(|e| format!("{}: {e}", cli.display()))?;
    if !o.status.success() {
        return Err(format!("{} info failed", cli.display()));
    }
    let info: serde_json::Value =
        serde_json::from_slice(&o.stdout).map_err(|e| format!("info: {e}"))?;
    match (info["core_version"].as_str(), info["target"].as_str()) {
        (Some(v), Some(t)) => Ok(spec_dir(root).join("goldens").join(v).join(t)),
        _ => Err("info has no core_version and target".into()),
    }
}

/// `conformance cli`: the shipped CLI itself through the `cli_driver`, judged against the
/// goldens of the core version and target it reports (#40: conformance on the exact artefact).
pub fn cli(cli: &Path) -> Result<(), String> {
    let root = crate::root::find_root()?;
    let cli = cli
        .canonicalize()
        .map_err(|e| format!("{}: {e}", cli.display()))?;
    let out = root.join("target/conformance/cli.jsonl");
    let mut c = match std::env::var_os("SUSSURRANTE_WHISPER_CLI_DRIVER") {
        Some(bin) => Command::new(bin),
        None => {
            let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            c.args([
                "run",
                "--locked",
                "--quiet",
                "-p",
                "sussurrante-whisper-conformance",
                "--bin",
                "cli_driver",
                "--",
            ]);
            c
        }
    };
    scrub_openmp(&mut c);
    let status = c
        .current_dir(&root)
        .arg("--cli")
        .arg(&cli)
        .arg("--cases")
        .arg(spec_dir(&root).join("cases"))
        .arg("--fixtures")
        .arg(spec_dir(&root).join("fixtures"))
        .arg("--registry")
        .arg(root.join("spec/registry.json"))
        .arg("--out")
        .arg(&out)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("the CLI driver failed".into());
    }
    let goldens = artefact_goldens(&root, &cli)?;
    let cases = load_cases(&spec_dir(&root).join("cases"))?;
    let lines = fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let report = judge(&cases, &goldens, "cli", &lines);
    print!("{}", report.render());
    if report.failures() == 0 {
        Ok(())
    } else {
        Err(format!("{} case(s) failed", report.failures()))
    }
}

/// `conformance rust`: the Rust crate's conformance driver (`rust/conformance-driver`), which runs the
/// cases through the crate's public API and the library adapter, judged with the comparator against
/// the goldens of the core version and target it was built with (the reference driver names them:
/// the crate compiles the same core). `SUSSURRANTE_WHISPER_RUST_DRIVER` names a prebuilt driver
/// binary to run instead of `cargo run`.
///
/// Like `php`, it serves the fake mirror in this process and prepares one cache root per
/// model-management case from `cache_before` (#60); the driver is told where the roots are and
/// judges nothing. The crate has no core install, so the core-install cases are `not_applicable`
/// (they are never prepared). The manifest declares no optional surface yet, so the samples and
/// abort cases are `not_applicable` too (#61).
pub fn rust() -> Result<(), String> {
    let root = crate::root::find_root()?;
    let manifest_path = root.join("rust/conformance-driver/manifest.json");
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(&manifest_path)
            .map_err(|e| format!("{}: {e}", manifest_path.display()))?,
    )
    .map_err(|e| format!("{}: {e}", manifest_path.display()))?;
    // The conformance manifest (not the goldens' MANIFEST.json), against its schema.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../spec/schemas/manifest.schema.json"))
            .map_err(|e| e.to_string())?;
    let validator = jsonschema::validator_for(&schema).map_err(|e| e.to_string())?;
    if let Some(e) = validator.iter_errors(&manifest).next() {
        return Err(format!("{}: {e}", manifest_path.display()));
    }
    let out = root.join("target/conformance/rust.jsonl");
    let cases = load_cases(&spec_dir(&root).join("cases"))?;
    let registry = root.join("spec/registry.json");
    let models_dir = crate::fetch::cache_root()?.join("models");
    let roots = root.join("target/conformance/rust-cache-roots");
    let _ = fs::remove_dir_all(&roots);
    fs::create_dir_all(&roots).map_err(|e| e.to_string())?;
    for case in cases
        .iter()
        .filter(|c| c.op != "transcribe" && !c.requires.iter().any(|t| t == "surface:core_install"))
    {
        if let Some(before) = case.raw.get("cache_before") {
            let model = case.raw["options"]["model"].as_str().unwrap_or_default();
            cache::prepare(&roots.join(&case.id), before, &registry, &models_dir, model)
                .map_err(|e| format!("case '{}': cache_before: {e}", case.id))?;
        }
    }
    let mut config = Config::new(&registry, &models_dir);
    config.cases_dir = Some(spec_dir(&root).join("cases"));
    let mirror = Mirror::start(config)?;
    let (have, total) = mirror.available();
    if have < total {
        eprintln!("mirror: serving {have} of {total} registry files; the rest answer 404 (cargo xtask core fetch)");
    }
    let mut c = match std::env::var_os("SUSSURRANTE_WHISPER_RUST_DRIVER") {
        Some(bin) => Command::new(bin),
        None => {
            let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            c.args([
                "run",
                "--locked",
                "--quiet",
                "-p",
                "sussurrante-whisper-rust-driver",
                "--",
            ]);
            c
        }
    };
    scrub_openmp(&mut c);
    let program = c.get_program().to_string_lossy().into_owned();
    let status = c
        .current_dir(&root)
        .arg("--cases")
        .arg(spec_dir(&root).join("cases"))
        .arg("--fixtures")
        .arg(spec_dir(&root).join("fixtures"))
        .arg("--mirror")
        .arg(format!("http://{}", mirror.addr()))
        .arg("--cache-roots")
        .arg(&roots)
        .arg("--out")
        .arg(&out)
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if !status.success() {
        return Err("the Rust conformance driver failed".into());
    }
    let dir = driver(&root, &["--print-goldens-dir"])
        .output()
        .map_err(|e| e.to_string())?;
    if !dir.status.success() {
        return Err("the reference driver could not name the goldens directory".into());
    }
    let goldens = PathBuf::from(String::from_utf8_lossy(&dir.stdout).trim());
    let lines = fs::read_to_string(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let evidence = Evidence {
        registry,
        cache_roots: roots,
        mirror_log: mirror.log(),
        core: None,
    };
    let report = judge_with(&cases, &goldens, "rust", &lines, Some(&evidence));
    print!("{}", report.render());
    if report.failures() == 0 {
        Ok(())
    } else {
        Err(format!("{} case(s) failed", report.failures()))
    }
}
