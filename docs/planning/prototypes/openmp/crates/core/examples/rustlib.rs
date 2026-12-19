//! "Rust library" path: the core crate used in-process, as the Rust package would.
//! usage: rustlib <model> <file> [options_json] [repeat]
use std::path::Path;
use wsp_core::*;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()))
        .map(|pages| pages * 4)
        .unwrap_or(0)
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let model = Model::load(Path::new(&a[1])).unwrap_or_else(|e| panic!("{e:?}"));
    eprintln!("{{\"load_ms\":{}}}", model.load_ms);
    let opts = Options::from_json(a.get(3).map(|s| s.as_str()).unwrap_or("{}")).unwrap();
    let repeat: usize = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(1);
    for i in 0..repeat {
        let out = envelope(model.transcribe(Input::Path(Path::new(&a[2])), &opts, &mut NoHooks));
        if repeat == 1 {
            println!("{out}");
        } else if i % 20 == 0 || i == repeat - 1 {
            eprintln!("{{\"i\":{i},\"rss_kb\":{}}}", rss_kb());
        }
    }
}
