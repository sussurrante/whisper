//! `comparator`: judge one conformance driver's JSONL output against the goldens.
//!
//! comparator --package <core|php|rust|go> --cases <dir> --goldens <dir> --driver <file.jsonl>
//!            [--registry <file> --cache-roots <dir> --mirror-log <file.jsonl>]
//!
//! The last three are the evidence of a run against the fake mirror (model-management cases):
//! the registry the caches were prepared from, one cache root per case (`<dir>/<case id>`), and
//! the mirror's request log (`GET /_log`).
//!
//! Prints one verdict per case and a summary; exits 1 if any case fails.
use conformance::judge::{judge_with, load_cases, Evidence};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("comparator: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<bool, String> {
    let (mut package, mut cases, mut goldens, mut driver) = (None, None, None, None);
    let (mut registry, mut roots, mut log) = (None, None, None);
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            "--package" => &mut package,
            "--cases" => &mut cases,
            "--goldens" => &mut goldens,
            "--driver" => &mut driver,
            "--registry" => &mut registry,
            "--cache-roots" => &mut roots,
            "--mirror-log" => &mut log,
            other => return Err(format!("unknown argument '{other}'")),
        };
        *slot = Some(args.next().ok_or(format!("{flag} needs a value"))?);
    }
    let need = |v: Option<String>, n: &str| v.ok_or(format!("missing {n}"));
    let package = need(package, "--package")?;
    let cases = load_cases(&PathBuf::from(need(cases, "--cases")?))?;
    let driver = need(driver, "--driver")?;
    let lines = std::fs::read_to_string(&driver).map_err(|e| format!("{driver}: {e}"))?;
    let evidence = match (registry, roots, log) {
        (None, None, None) => None,
        (Some(registry), Some(roots), Some(log)) => {
            let text = std::fs::read_to_string(&log).map_err(|e| format!("{log}: {e}"))?;
            let mirror_log = text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(serde_json::from_str)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("{log}: {e}"))?;
            Some(Evidence {
                registry: registry.into(),
                cache_roots: roots.into(),
                mirror_log,
                core: None,
            })
        }
        _ => return Err("--registry, --cache-roots and --mirror-log go together".into()),
    };
    let report = judge_with(
        &cases,
        &PathBuf::from(need(goldens, "--goldens")?),
        &package,
        &lines,
        evidence.as_ref(),
    );
    print!("{}", report.render());
    Ok(report.failures() == 0)
}
