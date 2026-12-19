//! Command line of the mirror, shared by `cargo xtask mirror` and the standalone `mirror`
//! binary CI builds once and hands to the jobs.

use super::{fake, Config, Mirror};
use std::path::PathBuf;

pub const HELP: &str = "\
mirror: the fake mirror for model-management and core-install cases (#41)

USAGE: mirror [--port N] [--bind ADDR] [--registry FILE] [--models DIR] [--cases DIR]
              [--core-dir DIR] [--log FILE] [--slow-chunk BYTES] [--slow-delay-ms MS] [--fake DIR]

  --port N / --bind ADDR  listen address (default 127.0.0.1:0, a free port)
  --registry FILE         registry to serve (default spec/registry.json of this repo)
  --models DIR            where the registry's files are (default <cache>/models, the layout
                          `cargo xtask core fetch` writes; <cache> is SUSSURRANTE_WHISPER_CACHE_DIR
                          or ~/.cache/sussurrante-whisper)
  --cases DIR             conformance cases whose `mirror` faults /case/<id>/ selects
                          (default spec/conformance/cases)
  --core-dir DIR          core release assets, <DIR>/<tag>/<asset> (default: none)
  --log FILE              also append the request log (JSONL) to FILE
  --slow-chunk / --slow-delay-ms  pace of the `slow` fault (default 16384 bytes per 50 ms)
  --fake DIR              write a small fake tree (registry, tiny files, one fake core release)
                          into DIR and serve it, for tests that must not use real models

Note: --models is the flat file cache `cargo xtask core fetch` writes (models/<file>), NOT a
package's model cache (models/<id>/<sha256>.bin). Never point a package's cache root at it.

Prints `listening <url>` first, then the environment to set. Runs until killed.
";

fn find_root() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    loop {
        if dir.join("spec/registry.json").is_file() {
            return Some(dir);
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn cache_root() -> Option<PathBuf> {
    if let Some(c) = std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        return Some(PathBuf::from(c));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/sussurrante-whisper"))
}

/// Parse the arguments into a `Config`; `Ok(None)` means help was printed.
pub fn parse(args: &[String]) -> Result<Option<Config>, String> {
    let mut registry = None;
    let mut models = None;
    let mut cases = None;
    let mut core_dir = None;
    let mut log_file = None;
    let mut fake_dir: Option<PathBuf> = None;
    let mut bind = "127.0.0.1:0".to_string();
    let mut chunk = None;
    let mut delay = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |what: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{what} needs a value"))
        };
        match a.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "--port" => bind = format!("127.0.0.1:{}", value("--port")?),
            "--bind" => bind = value("--bind")?,
            "--registry" => registry = Some(PathBuf::from(value("--registry")?)),
            "--models" => models = Some(PathBuf::from(value("--models")?)),
            "--cases" => cases = Some(PathBuf::from(value("--cases")?)),
            "--core-dir" => core_dir = Some(PathBuf::from(value("--core-dir")?)),
            "--log" => log_file = Some(PathBuf::from(value("--log")?)),
            "--fake" => fake_dir = Some(PathBuf::from(value("--fake")?)),
            "--slow-chunk" => {
                chunk = Some(
                    value("--slow-chunk")?
                        .parse()
                        .map_err(|_| "bad --slow-chunk")?,
                )
            }
            "--slow-delay-ms" => {
                delay = Some(
                    value("--slow-delay-ms")?
                        .parse()
                        .map_err(|_| "bad --slow-delay-ms")?,
                )
            }
            other => return Err(format!("unknown argument '{other}' (see --help)")),
        }
    }
    let mut config = if let Some(dir) = fake_dir {
        let tree = fake::write(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut c = Config::new(
            registry.as_deref().unwrap_or(&tree.registry),
            models.as_deref().unwrap_or(&tree.models_dir),
        );
        c.cases_dir = Some(cases.unwrap_or(tree.cases_dir));
        c.core_dir = Some(core_dir.unwrap_or(tree.core_dir));
        c
    } else {
        let root = find_root();
        let need = |p: Option<PathBuf>, what: &str| {
            p.ok_or_else(|| {
                format!("{what} not given and no repo found from the current directory")
            })
        };
        let registry = need(
            registry.or_else(|| root.as_ref().map(|r| r.join("spec/registry.json"))),
            "--registry",
        )?;
        let models = need(
            models.or_else(|| cache_root().map(|c| c.join("models"))),
            "--models",
        )?;
        let mut c = Config::new(&registry, &models);
        c.cases_dir = cases.or_else(|| root.map(|r| r.join("spec/conformance/cases")));
        c.core_dir = core_dir;
        c
    };
    config.bind = bind;
    config.log_file = log_file;
    if let Some(c) = chunk {
        config.slow_chunk = c;
    }
    if let Some(d) = delay {
        config.slow_delay_ms = d;
    }
    Ok(Some(config))
}

/// Start the mirror, print its address and the environment, and serve until killed.
pub fn run(args: &[String]) -> Result<(), String> {
    let Some(config) = parse(args)? else {
        return Ok(());
    };
    let mirror = Mirror::start(config)?;
    let url = format!("http://{}", mirror.addr());
    println!("listening {url}");
    println!("HF_ENDPOINT={url}");
    println!("SUSSURRANTE_WHISPER_MIRROR={url}");
    let (have, total) = mirror.available();
    if have < total {
        eprintln!("mirror: serving {have} of {total} registry files; the rest answer 404 (run `cargo xtask core fetch`, or fill --models)");
    }
    use std::io::Write;
    let _ = std::io::stdout().flush();
    loop {
        std::thread::park();
    }
}
