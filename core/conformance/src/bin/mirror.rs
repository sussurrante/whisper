//! `mirror`: the fake mirror as a standalone binary, built once per CI run and passed to the jobs.
//! `cargo xtask mirror` runs the same code. See `mirror --help`.
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match conformance::mirror::cli::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mirror: {e}");
            ExitCode::from(2)
        }
    }
}
