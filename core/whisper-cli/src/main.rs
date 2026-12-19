//! The process adapter: the Native core as a command-line process, one transcription per run.
//!
//! ```text
//! sussurrante-whisper info
//! sussurrante-whisper transcribe --model <path> [--options <json>] [--run <json>] <audio-file>
//! ```
//!
//! The envelope goes to stdout. Exit status: 0 for a success envelope, 1 for a failure
//! envelope, 64 for a usage error (no envelope: the arguments are the adapter's, not the
//! core's).
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;
use sussurrante_whisper_core::{failure_envelope, info_json, Adapter, AudioInput, Call, Model};

const USAGE: &str = "usage: sussurrante-whisper info\n       sussurrante-whisper transcribe --model <path> [--options <json>] [--run <json>] <audio-file>";

fn main() -> ExitCode {
    // core_ms counts from here, so under this adapter it includes the model load.
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("info") if args.len() == 1 => emit(&info_json(), ExitCode::SUCCESS),
        Some("transcribe") => match parse_transcribe(&args[1..]) {
            Some((model, options, run, file)) => transcribe(started, model, options, run, file),
            None => usage(),
        },
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(64)
}

fn parse_transcribe(args: &[String]) -> Option<(&str, &str, &str, &str)> {
    let (mut model, mut options, mut run, mut file) = (None, "{}", "{}", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--model" => model = Some(it.next()?.as_str()),
            "--options" => options = it.next()?.as_str(),
            "--run" => run = it.next()?.as_str(),
            f if !f.starts_with("--") && file.is_none() => file = Some(f),
            _ => return None,
        }
    }
    Some((model?, options, run, file?))
}

fn transcribe(started: Instant, model: &str, options: &str, run: &str, file: &str) -> ExitCode {
    let load = Instant::now();
    let envelope = match Model::load(Path::new(model)) {
        Ok(m) => m.transcribe_with(
            AudioInput::File(Path::new(file)),
            options,
            run,
            None,
            Call {
                adapter: Adapter::Process,
                started,
                load_ms: Some(load.elapsed().as_millis() as u64),
            },
        ),
        Err(e) => failure_envelope(&e),
    };
    let status = if envelope.starts_with(r#"{"ok":true"#) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    emit(&envelope, status)
}

/// Write one line to stdout; a closed or full stdout is exit 1, never a panic.
fn emit(line: &str, status: ExitCode) -> ExitCode {
    match writeln!(std::io::stdout().lock(), "{line}") {
        Ok(()) => status,
        Err(_) => ExitCode::from(1),
    }
}
