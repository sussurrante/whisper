//! Process adapter: one process per transcription.
//! wsp info
//! wsp transcribe --model M [--options JSON] FILE   -> envelope on stdout, progress JSON lines on stderr
//! wsp load --model M                               -> {"load_ms":..}
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use wsp_core::*;

struct StderrHooks;
impl Hooks for StderrHooks {
    fn progress(&mut self, p: i32) {
        let _ = writeln!(std::io::stderr(), "{{\"progress\":{p}}}");
    }
}

fn arg(a: &[String], name: &str) -> Option<String> {
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("info") => {
            println!("{}", info_json());
            ExitCode::SUCCESS
        }
        Some("load") => {
            let m = arg(&a, "--model").expect("--model");
            match Model::load(Path::new(&m)) {
                Ok(model) => { println!("{{\"load_ms\":{}}}", model.load_ms); ExitCode::SUCCESS }
                Err(e) => { println!("{}", error_json(&e)); ExitCode::from(2) }
            }
        }
        Some("transcribe") => {
            let m = arg(&a, "--model").expect("--model");
            let o = arg(&a, "--options").unwrap_or_else(|| "{}".into());
            let file = a.last().unwrap().clone();
            let opts = match Options::from_json(&o) {
                Ok(o) => o,
                Err(e) => { println!("{}", error_json(&e)); return ExitCode::from(2) }
            };
            let model = match Model::load(Path::new(&m)) {
                Ok(m) => m,
                Err(e) => { println!("{}", error_json(&e)); return ExitCode::from(2) }
            };
            let _ = writeln!(std::io::stderr(), "{{\"load_ms\":{}}}", model.load_ms);
            let r = model.transcribe(Input::Path(Path::new(&file)), &opts, &mut StderrHooks);
            let ok = r.is_ok();
            println!("{}", envelope(r));
            if ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        _ => {
            eprintln!("usage: wsp info | load --model M | transcribe --model M [--options JSON] FILE");
            ExitCode::from(64)
        }
    }
}
