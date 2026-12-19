//! `comparator`: judge one conformance driver's JSONL output against the goldens.
//!
//! comparator --package <core|php|rust|go> --cases <dir> --goldens <dir> --driver <file.jsonl>
//!
//! Prints one verdict per case and a summary; exits 1 if any case fails.
use conformance::judge::{judge, load_cases};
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
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let slot = match flag.as_str() {
            "--package" => &mut package,
            "--cases" => &mut cases,
            "--goldens" => &mut goldens,
            "--driver" => &mut driver,
            other => return Err(format!("unknown argument '{other}'")),
        };
        *slot = Some(args.next().ok_or(format!("{flag} needs a value"))?);
    }
    let need = |v: Option<String>, n: &str| v.ok_or(format!("missing {n}"));
    let package = need(package, "--package")?;
    let cases = load_cases(&PathBuf::from(need(cases, "--cases")?))?;
    let driver = need(driver, "--driver")?;
    let lines = std::fs::read_to_string(&driver).map_err(|e| format!("{driver}: {e}"))?;
    let report = judge(
        &cases,
        &PathBuf::from(need(goldens, "--goldens")?),
        &package,
        &lines,
    );
    print!("{}", report.render());
    Ok(report.failures() == 0)
}
