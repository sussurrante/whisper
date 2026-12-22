//! bench_report <records.jsonl>... [--markdown <file>] [--check-publishable]
//!
//! Summarises driver bench records. Prints the Markdown report (or writes it to a file).
//! `--check-publishable` exits non-zero, listing why, when the records may not be published.
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut files = Vec::new();
    let mut markdown = None;
    let mut check = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--markdown" => markdown = it.next(),
            "--check-publishable" => check = true,
            f => files.push(f.to_string()),
        }
    }
    let mut text = String::new();
    for f in &files {
        match std::fs::read_to_string(f) {
            Ok(t) => text.push_str(&t),
            Err(e) => {
                eprintln!("bench_report: {f}: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    let records = match bench::parse(&text) {
        Ok(r) if !r.is_empty() => r,
        Ok(_) => {
            eprintln!("bench_report: no records");
            return ExitCode::FAILURE;
        }
        Err(e) => {
            eprintln!("bench_report: {e}");
            return ExitCode::FAILURE;
        }
    };
    let md = bench::render(&records);
    match markdown {
        Some(p) => {
            if let Err(e) = std::fs::write(&p, &md) {
                eprintln!("bench_report: {p}: {e}");
                return ExitCode::FAILURE;
            }
        }
        None => print!("{md}"),
    }
    if check {
        let problems = bench::publishable(&records);
        if !problems.is_empty() {
            eprintln!("bench_report: these records may not be published:");
            for p in problems {
                eprintln!("  - {p}");
            }
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
