//! `cargo xtask bench`: the one local command of the benchmark (#48, method: #22).
//!
//! It builds the core in release, captures the machine's facts, runs every driver's `--bench`
//! mode (the core reference driver for `library`, the PHP driver for `ffi` and `process`) and the
//! `whisper-cli` baseline built from the same engine commit, runs the queue-throughput shapes, and
//! summarises the records with `bench_report`. Everything lands in `target/bench/<run>/` and is
//! labelled INDICATIVE. Only `--publish --machine <name>` (the maintainer, on named, idle
//! hardware, the whole plan, at least 5 repeats) writes `bench/results/<core version>/<target>/`;
//! committing those files is a separate, deliberate step.
mod engine_cli;
mod fixtures;
mod host;
mod plan;

use fixtures::Resolved;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

#[derive(Default)]
pub struct Options {
    pub machine: Option<String>,
    pub publish: bool,
    pub repeats: Option<u32>,
    pub models: Vec<String>,
    pub fixtures: Vec<String>,
    pub adapters: Vec<String>,
    pub no_queue: bool,
    pub quick: bool,
    pub out: Option<PathBuf>,
}

/// Why these options may not make a published run (empty: they may). A published run is the
/// whole plan, measured at least `MIN_REPEATS` times, on hardware the maintainer names.
pub fn publish_refusals(o: &Options, ci: bool) -> Vec<String> {
    let mut p = Vec::new();
    if !o.publish {
        return p;
    }
    if o.machine.as_deref().is_none_or(str::is_empty) {
        p.push("--publish needs --machine <name>: a published figure names its hardware".into());
    }
    if ci {
        p.push("a CI run is never published (CI numbers are indicative only)".into());
    }
    if o.quick
        || !o.models.is_empty()
        || !o.fixtures.is_empty()
        || !o.adapters.is_empty()
        || o.no_queue
    {
        p.push("--publish runs the whole plan: no --quick, --model, --fixture, --adapter or --no-queue".into());
    }
    if o.repeats.is_some_and(|r| (r as usize) < bench::MIN_REPEATS) {
        p.push(format!(
            "--publish needs at least {} repeats",
            bench::MIN_REPEATS
        ));
    }
    p
}

/// The jobs file of one model: its fixtures at each thread count, for every driver.
pub fn jobs_json(
    model: &str,
    model_path: &Path,
    sha: &str,
    fixtures: &[Resolved],
    threads: &[u32],
) -> Value {
    let jobs: Vec<Value> = fixtures
        .iter()
        .flat_map(|f| {
            threads.iter().map(move |t| {
                json!({"fixture": f.name, "path": f.path, "fixture_sha256": f.sha256,
                       "duration_ms": f.duration_ms, "language": f.language, "threads": t})
            })
        })
        .collect();
    json!({"model": model, "model_path": model_path, "model_sha256": sha, "jobs": jobs})
}

fn scrub(c: &mut Command) -> &mut Command {
    // A host's OpenMP thread caps would move the effective threads (spec/conformance.md).
    for v in [
        "OMP_THREAD_LIMIT",
        "KMP_ALL_THREADS",
        "KMP_DEVICE_THREAD_LIMIT",
        "OMP_MAX_ACTIVE_LEVELS",
    ] {
        c.env_remove(v);
    }
    c
}

fn run(mut c: Command, what: &str) -> Result<(), String> {
    eprintln!("bench: {what}");
    let s = scrub(&mut c).status().map_err(|e| format!("{what}: {e}"))?;
    s.success().then_some(()).ok_or(format!("{what} failed"))
}

fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    fs::write(
        path,
        serde_json::to_string_pretty(v).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{}: {e}", path.display()))
}

fn today() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "undated".into())
}

fn stamp() -> String {
    Command::new("date")
        .arg("+%Y%m%dT%H%M%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join(name))
            .find(|f| f.is_file())
    })
}

fn pick(all: &[String], wanted: &[String], what: &str) -> Result<Vec<String>, String> {
    for w in wanted {
        if !all.contains(w) {
            return Err(format!(
                "unknown {what} '{w}': the plan has {}",
                all.join(", ")
            ));
        }
    }
    Ok(if wanted.is_empty() {
        all.to_vec()
    } else {
        all.iter().filter(|a| wanted.contains(a)).cloned().collect()
    })
}

pub fn run_bench(root: &Path, mut o: Options) -> Result<(), String> {
    if o.quick {
        o.models = vec!["tiny".into()];
        o.fixtures = vec!["en_clean".into()];
        o.repeats.get_or_insert(2);
        o.no_queue = true;
    }
    let ci = std::env::var_os("CI").is_some() || std::env::var_os("GITHUB_ACTIONS").is_some();
    let refusals = publish_refusals(&o, ci);
    if !refusals.is_empty() {
        return Err(refusals.join("\n"));
    }
    let registry: Value = serde_json::from_str(
        &fs::read_to_string(root.join("spec/registry.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let ids: Vec<String> = registry["models"]
        .as_array()
        .ok_or("registry has no models")?
        .iter()
        .filter_map(|m| m["id"].as_str().map(String::from))
        .collect();
    let plan = plan::parse(
        &fs::read_to_string(root.join("bench/plan.json")).map_err(|e| e.to_string())?,
        &ids,
    )?;
    let repeats = o.repeats.unwrap_or(plan.repeats);
    let models = pick(&plan.models, &o.models, "model")?;
    let fixture_names: Vec<String> = plan.fixtures.iter().map(|f| f.name.clone()).collect();
    let wanted_fixtures = pick(&fixture_names, &o.fixtures, "fixture")?;
    let adapters = pick(&plan::ADAPTERS.map(String::from), &o.adapters, "adapter")?;
    let cache = crate::fetch::cache_root()?;
    let indicative = !o.publish;
    let run_dir = o
        .out
        .clone()
        .unwrap_or_else(|| root.join("target/bench").join(stamp()));
    fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
    let mut skipped: Vec<String> = Vec::new();

    // 1. The core, in release (the driver, the cdylib, the CLI, the summariser).
    run(
        {
            let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
            c.current_dir(root).args([
                "build",
                "--release",
                "--locked",
                "-p",
                "sussurrante-whisper-cdylib",
                "-p",
                "sussurrante-whisper-cli",
                "-p",
                "sussurrante-whisper-reference-driver",
                "-p",
                "sussurrante-whisper-bench",
            ]);
            c
        },
        "building the core in release",
    )?;
    let release = root.join("target/release");
    let info: Value = {
        let out = Command::new(release.join("sussurrante-whisper"))
            .arg("info")
            .output()
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&out.stdout).map_err(|e| format!("info: {e}"))?
    };
    let pin_text =
        fs::read_to_string(root.join("core/whisper-sys/engine.pin")).map_err(|e| e.to_string())?;
    let commit = pin_text
        .lines()
        .find_map(|l| l.strip_prefix("commit = "))
        .ok_or("engine.pin has no commit")?
        .trim()
        .to_string();

    // 2. Models, verified against the registry.
    let mut model_files: Vec<(String, PathBuf, String)> = Vec::new();
    for m in &models {
        let entry = registry["models"]
            .as_array()
            .and_then(|a| a.iter().find(|e| e["id"] == m.as_str()))
            .ok_or("model not in registry")?;
        let path = cache.join("models").join(
            entry["source"]["file"]
                .as_str()
                .ok_or("registry entry without a file")?,
        );
        let sha = entry["sha256"].as_str().unwrap_or_default().to_string();
        let bytes = fs::read(&path).map_err(|_| {
            format!(
                "model '{m}' is not in the cache ({}): cargo xtask core fetch --model {m}",
                path.display()
            )
        })?;
        if fixtures::sha256_hex(&bytes) != sha {
            return Err(format!(
                "{} does not match the registry's SHA-256 for '{m}'",
                path.display()
            ));
        }
        model_files.push((m.clone(), path, sha));
    }

    // 3. Fixtures.
    let ffmpeg = on_path("ffmpeg");
    let mut resolved: Vec<Resolved> = Vec::new();
    let needed = fixtures::needed(&plan.fixtures, &wanted_fixtures);
    for f in plan.fixtures.iter().filter(|f| needed.contains(&f.name)) {
        match fixtures::resolve(
            f,
            &resolved,
            &cache,
            !o.publish,
            ffmpeg.as_deref(),
            &crate::fetch::download,
        ) {
            Ok(r) => resolved.push(r),
            Err(e) if o.publish => return Err(format!("a published run needs every fixture: {e}")),
            Err(e) => skipped.push(format!("fixture {}: {e}", f.name)),
        }
    }
    let measured: Vec<Resolved> = resolved
        .iter()
        .filter(|r| wanted_fixtures.contains(&r.name))
        .cloned()
        .collect();
    if measured.is_empty() {
        return Err(format!(
            "no fixture to measure:\n  {}",
            skipped.join("\n  ")
        ));
    }
    // 5. The adapters' tools.
    let mut adapters = adapters;
    let php = std::env::var_os("PHP")
        .map(PathBuf::from)
        .unwrap_or_else(|| "php".into());
    let php_dir = root.join("php");
    let ffi_ok = Command::new(&php)
        .args(["-r", "exit(extension_loaded('ffi') ? 0 : 1);"])
        .status()
        .is_ok_and(|s| s.success());
    let php_ready = php_dir.join("vendor/autoload.php").is_file();
    for a in ["ffi", "process"] {
        if adapters.iter().any(|x| x == a) && (!php_ready || (a == "ffi" && !ffi_ok)) {
            let why = if !php_ready {
                "php/vendor is missing (composer install in php/)"
            } else {
                "this PHP has no ext-ffi (set PHP=/usr/bin/php or similar)"
            };
            if o.publish {
                return Err(format!("a published run needs the {a} adapter: {why}"));
            }
            skipped.push(format!("adapter {a}: {why}"));
            adapters.retain(|x| x != a);
        }
    }
    let pin = if adapters.iter().any(|a| a == "ffi" || a == "process") {
        Some(
            crate::release::conformance_release(
                &release,
                &root.join("target/bench/php-core"),
                None,
            )?
            .pin,
        )
    } else {
        None
    };
    let cli = if adapters.iter().any(|a| a == "whisper-cli") {
        Some(engine_cli::ensure(root, &cache, &commit)?)
    } else {
        None
    };
    // 6. The host's facts, attached to every record. Read last, after the tool's own heavy work
    // (the release build, hashing the models, the baseline build), because a published run needs
    // an idle machine and that work is still in the load average for a few minutes.
    let mut facts = host::capture(o.machine.as_deref(), indicative).host;
    if o.publish {
        let load = host::wait_until_idle(
            host::read_load1,
            std::thread::sleep,
            bench::IDLE_LOAD1_MAX,
            std::time::Duration::from_secs(20 * 60),
            std::time::Duration::from_secs(15),
        )?;
        facts.insert("load1_before".into(), json!(load));
    }
    let cores = facts["affinity_cores"]
        .as_u64()
        .or(facts["cores"].as_u64())
        .unwrap_or(1) as u32;
    for k in ["target", "core_version"] {
        facts.insert(k.into(), info[k].clone());
    }
    facts.insert("engine_commit".into(), json!(commit));
    facts.insert(
        "fixtures".into(),
        measured
            .iter()
            .map(|r| (r.name.clone(), fixtures::facts(r)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
    );
    facts.insert("skipped".into(), json!(skipped));
    let host_json = run_dir.join("host.json");
    write_json(&host_json, &Value::Object(facts))?;

    // 7. Per model, per adapter.
    let threads = plan::thread_counts(&plan.threads, cores);
    let mut outputs: Vec<PathBuf> = Vec::new();
    for (model, path, sha) in &model_files {
        let jobs = run_dir.join(format!("jobs-{model}.json"));
        write_json(&jobs, &jobs_json(model, path, sha, &measured, &threads))?;
        for a in &adapters {
            let out = run_dir.join(format!("{model}-{a}.jsonl"));
            let n = repeats.to_string();
            let c = match a.as_str() {
                "library" => {
                    let mut c = Command::new(release.join("reference_driver"));
                    c.args(["--bench", &n, "--jobs"])
                        .arg(&jobs)
                        .arg("--registry")
                        .arg(root.join("spec/registry.json"))
                        .arg("--host")
                        .arg(&host_json)
                        .arg("--out")
                        .arg(&out);
                    c
                }
                "ffi" | "process" => {
                    let mut c = Command::new(&php);
                    c.current_dir(root)
                        .env("SUSSURRANTE_WHISPER_CORE_DIR", &release)
                        .arg(php_dir.join("tests/conformance/driver.php"))
                        .args(["--bench", &n, "--adapter", a, "--jobs"])
                        .arg(&jobs)
                        .arg("--host")
                        .arg(&host_json)
                        .arg("--core-pin")
                        .arg(pin.as_ref().expect("pinned"))
                        .arg("--out")
                        .arg(&out);
                    c
                }
                _ => {
                    let mut c = Command::new(release.join("cli_baseline"));
                    c.args(["--cli"])
                        .arg(cli.as_ref().expect("built"))
                        .args(["--repeats", &n, "--jobs"])
                        .arg(&jobs)
                        .arg("--host")
                        .arg(&host_json)
                        .arg("--out")
                        .arg(&out);
                    c
                }
            };
            run(c, &format!("{model}: {a}"))?;
            outputs.push(out);
        }
    }

    // 8. Queue throughput: W concurrent PHP workers x T threads, W x T = available cores.
    let queue_fixture = measured.iter().find(|f| f.name == plan.queue.fixture);
    if !o.no_queue && adapters.iter().any(|a| a == "ffi") {
        if let Some(qf) = queue_fixture {
            for (model, path, sha) in model_files
                .iter()
                .filter(|(m, _, _)| plan.queue.models.contains(m))
            {
                for (w, t) in plan::queue_shapes(&plan.queue.workers, cores) {
                    let jobs = run_dir.join(format!("jobs-{model}-queue-{w}x{t}.json"));
                    write_json(
                        &jobs,
                        &jobs_json(model, path, sha, std::slice::from_ref(qf), &[t]),
                    )?;
                    // Each repeat is an independent window: every worker starts afresh (loads
                    // its model, one discarded call), then all run one job together.
                    for run in 0..repeats {
                        outputs.extend(run_queue(
                            root,
                            &php,
                            &release,
                            pin.as_ref().expect("pinned"),
                            &jobs,
                            &host_json,
                            &run_dir,
                            model,
                            (w, t),
                            run,
                        )?);
                    }
                }
            }
        } else {
            skipped.push(format!(
                "queue throughput: fixture {} is not being measured",
                plan.queue.fixture
            ));
        }
    }

    // 9. Summarise.
    let records = run_dir.join("records.jsonl");
    let mut all = String::new();
    for p in &outputs {
        all.push_str(&fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    fs::write(&records, &all).map_err(|e| e.to_string())?;
    let report = run_dir.join("report.md");
    let mut c = Command::new(release.join("bench_report"));
    c.arg(&records).arg("--markdown").arg(&report);
    if o.publish {
        c.arg("--check-publishable");
    }
    run(c, "summarising")?;
    println!(
        "bench: records {}\nbench: report  {}",
        records.display(),
        report.display()
    );
    if o.publish {
        let dir = root
            .join("bench/results")
            .join(info["core_version"].as_str().unwrap_or("unknown"))
            .join(info["target"].as_str().unwrap_or("unknown"));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let date = today();
        let (jsonl, md) = (
            dir.join(format!("{date}.jsonl")),
            dir.join(format!("{date}.md")),
        );
        if jsonl.exists() || md.exists() {
            return Err(format!(
                "{} already exists: a published run is never overwritten",
                jsonl.display()
            ));
        }
        fs::copy(&records, &jsonl).map_err(|e| e.to_string())?;
        fs::copy(&report, &md).map_err(|e| e.to_string())?;
        println!("bench: published run written to {}\nbench: review it, then commit the pair (bench/README.md)", dir.display());
    } else {
        println!(
            "bench: INDICATIVE run (not a published run): nothing was written under bench/results/"
        );
    }
    if !skipped.is_empty() {
        println!("bench: not measured:\n  {}", skipped.join("\n  "));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_queue(
    root: &Path,
    php: &Path,
    release: &Path,
    pin: &Path,
    jobs: &Path,
    host: &Path,
    run_dir: &Path,
    model: &str,
    (w, t): (u32, u32),
    run: u32,
) -> Result<Vec<PathBuf>, String> {
    eprintln!("bench: queue {model} {w}x{t}, window {run}");
    let sync = run_dir.join(format!("sync-{model}-{w}x{t}-{run}"));
    let _ = fs::remove_dir_all(&sync);
    fs::create_dir_all(&sync).map_err(|e| e.to_string())?;
    let mut kids: Vec<(Child, PathBuf)> = Vec::new();
    for k in 0..w {
        let out = run_dir.join(format!("{model}-queue-{w}x{t}-w{run}-{k}.jsonl"));
        let mut c = Command::new(php);
        c.current_dir(root)
            .env("SUSSURRANTE_WHISPER_CORE_DIR", release)
            .arg(root.join("php/tests/conformance/driver.php"))
            .args(["--bench", "1", "--adapter", "ffi", "--jobs"])
            .arg(jobs)
            .arg("--host")
            .arg(host)
            .arg("--core-pin")
            .arg(pin)
            .arg("--queue")
            .arg(format!("{w}:{k}:{run}"))
            .arg("--sync")
            .arg(&sync)
            .arg("--out")
            .arg(&out);
        kids.push((scrub(&mut c).spawn().map_err(|e| e.to_string())?, out));
    }
    // Every worker has loaded its model and finished its discarded call: now they overlap.
    loop {
        let ready = (0..w)
            .filter(|k| sync.join(format!("ready.{k}")).is_file())
            .count() as u32;
        if ready == w {
            break;
        }
        for (kid, _) in kids.iter_mut() {
            if let Some(s) = kid.try_wait().map_err(|e| e.to_string())? {
                if !s.success() {
                    for (k, _) in kids.iter_mut() {
                        let _ = k.kill();
                    }
                    return Err("a queue worker failed before the start".into());
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    fs::write(sync.join("go"), "").map_err(|e| e.to_string())?;
    let mut outs = Vec::new();
    for (mut kid, out) in kids {
        if !kid.wait().map_err(|e| e.to_string())?.success() {
            return Err("a queue worker failed".into());
        }
        outs.push(out);
    }
    Ok(outs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn named() -> Options {
        Options {
            machine: Some("Box".into()),
            publish: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_published_run_needs_a_machine_name() {
        let o = Options {
            publish: true,
            ..Default::default()
        };
        assert!(publish_refusals(&o, false)
            .iter()
            .any(|r| r.contains("--machine")));
        assert!(publish_refusals(&named(), false).is_empty());
    }

    #[test]
    fn a_published_run_is_the_whole_plan_with_enough_repeats_and_never_on_ci() {
        for o in [
            Options {
                quick: true,
                ..named()
            },
            Options {
                models: vec!["tiny".into()],
                ..named()
            },
            Options {
                fixtures: vec!["en_clean".into()],
                ..named()
            },
            Options {
                adapters: vec!["ffi".into()],
                ..named()
            },
            Options {
                no_queue: true,
                ..named()
            },
        ] {
            assert!(
                publish_refusals(&o, false)
                    .iter()
                    .any(|r| r.contains("whole plan")),
                "filtered runs are indicative"
            );
        }
        assert!(publish_refusals(
            &Options {
                repeats: Some(4),
                ..named()
            },
            false
        )
        .iter()
        .any(|r| r.contains("at least 5")));
        assert!(publish_refusals(
            &Options {
                repeats: Some(5),
                ..named()
            },
            false
        )
        .is_empty());
        assert!(publish_refusals(&named(), true)
            .iter()
            .any(|r| r.contains("CI")));
    }

    #[test]
    fn an_indicative_run_is_never_refused_for_what_it_leaves_out() {
        let o = Options {
            quick: true,
            models: vec!["tiny".into()],
            ..Default::default()
        };
        assert!(publish_refusals(&o, true).is_empty());
    }

    #[test]
    fn jobs_are_each_fixture_at_each_thread_count() {
        let f = |n: &str, lang: Option<&str>| Resolved {
            name: n.into(),
            path: Path::new("/a").join(n),
            sha256: "s".into(),
            duration_ms: 5,
            provenance: fixtures::Provenance::Fetched,
            source: None,
            language: lang.map(String::from),
        };
        let j = jobs_json(
            "tiny",
            Path::new("/m.bin"),
            "ab",
            &[f("en", Some("en")), f("it", None)],
            &[4, 22],
        );
        let jobs = j["jobs"].as_array().unwrap();
        assert_eq!(jobs.len(), 4);
        assert_eq!(
            (jobs[0]["fixture"].as_str(), jobs[0]["threads"].as_u64()),
            (Some("en"), Some(4))
        );
        assert_eq!(
            (jobs[3]["fixture"].as_str(), jobs[3]["threads"].as_u64()),
            (Some("it"), Some(22))
        );
        assert!(jobs[3]["language"].is_null(), "it_30s has no language set");
        assert_eq!(j["model_path"], "/m.bin");
    }

    #[test]
    fn unknown_names_are_refused_with_the_plan_listed() {
        let all = vec!["a".to_string(), "b".to_string()];
        assert!(pick(&all, &["c".into()], "model")
            .unwrap_err()
            .contains("a, b"));
        assert_eq!(pick(&all, &[], "model").unwrap(), all);
        assert_eq!(pick(&all, &["b".into()], "model").unwrap(), ["b"]);
    }
}
