//! `cargo xtask conformance`: the core reference driver plus the comparator, and the
//! generated fixtures. The PHP path is stubbed until #34.
//!
//! `core` builds and runs the reference driver (which needs the engine, the `base` model and
//! the fixture: `cargo xtask core fetch`), then judges its JSONL with the comparator library
//! in this process. `core --bless` is the only way a golden is written: the driver writes
//! it, and the comparator then judges the fresh output against it.

use conformance::judge::{judge, load_cases};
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

fn driver(root: &Path, extra: &[&str]) -> Command {
    let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    c.current_dir(root)
        .args([
            "run",
            "--locked",
            "--quiet",
            "-p",
            "sussurrante-whisper-reference-driver",
            "--",
        ])
        .arg("--cases")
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

pub fn core(bless: bool, seal: bool) -> Result<(), String> {
    let root = crate::root::find_root()?;
    let out = root.join("target/conformance/core.jsonl");
    let out_s = out.display().to_string();
    let run = |mut c: Command| -> Result<std::process::Output, String> {
        let o = c.output().map_err(|e| e.to_string())?;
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
