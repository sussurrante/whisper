//! ADR 0004's release requirement: the core's OpenMP blocktime of 0 must not slow
//! single-process inference by more than 5 % against libomp's usual default of 200 ms of spinning,
//! set explicitly: LLVM's libomp defaults to 0 on a hybrid (P/E core) CPU, so "the default" would compare 0 with 0 there.
//!
//! One binary, two modes. The parent starts fresh child processes, alternating blocktime 0
//! and 200 ms, because the runtime is configured once per process; each child loads
//! the model, makes one untimed warm-up call, then `--runs` timed calls, and prints the
//! Diagnostics `inference_ms` of each. The parent reports the medians per setting, the
//! spread, and the slowdown, and exits 1 when the median slowdown is above `--max-slowdown` (no limit by default).
//!
//! `--procs N` starts N children of the same setting at once instead of one: with N times
//! `--threads` above the cores it is the oversubscribed case blocktime 0 is meant for (ADR 0004).
//! The limit then applies to the speed-up instead of a slowdown: it is only reported.
//!
//! cargo run --release -p sussurrante-whisper-core --example openmp_blocktime -- \
//!     --model ggml-base.bin --audio jfk.wav [--threads 4] [--rounds 10] [--runs 3] [--max-slowdown 5]
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;
use sussurrante_whisper_core::engine::set_blocktime_for_benchmark;
use sussurrante_whisper_core::{Adapter, Call, Model};

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn child(args: &[String]) {
    let model = PathBuf::from(arg(args, "--model").expect("--model"));
    let audio = PathBuf::from(arg(args, "--audio").expect("--audio"));
    let threads = arg(args, "--threads").unwrap_or("4".into());
    let runs: usize = arg(args, "--runs").map_or(3, |r| r.parse().unwrap());
    set_blocktime_for_benchmark(arg(args, "--blocktime").unwrap().parse().unwrap());
    let m = Model::load(&model).expect("load");
    let options = format!(r#"{{"threads":{threads}}}"#);
    let call = || Call {
        adapter: Adapter::Library,
        started: Instant::now(),
        load_ms: None,
    };
    m.transcribe_file(&audio, &options, call());
    let times: Vec<u64> = (0..runs)
        .map(|_| {
            let env: serde_json::Value =
                serde_json::from_str(&m.transcribe_file(&audio, &options, call())).unwrap();
            env["diag"]["inference_ms"]
                .as_u64()
                .unwrap_or_else(|| panic!("no inference_ms in {env}"))
        })
        .collect();
    println!("{}", serde_json::to_string(&times).unwrap());
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn parent(args: &[String]) -> bool {
    let me = std::env::current_exe().unwrap();
    let rounds: usize = arg(args, "--rounds").map_or(10, |r| r.parse().unwrap());
    let procs: usize = arg(args, "--procs").map_or(1, |r| r.parse().unwrap());
    let max: f64 = arg(args, "--max-slowdown").map_or(f64::INFINITY, |r| r.parse().unwrap());
    let mut by_setting: [Vec<f64>; 2] = [vec![], vec![]];
    let mut pair_ratios = vec![];
    for round in 0..rounds {
        // Alternate which setting goes first, so a drifting machine doesn't favour one.
        let order = if round % 2 == 0 { [0, 1] } else { [1, 0] };
        let mut round_medians = [0.0; 2];
        for i in order {
            let bt = if i == 0 { "0" } else { "200" };
            let children: Vec<_> = (0..procs)
                .map(|_| {
                    Command::new(&me)
                        .args(args)
                        .args(["--child", "--blocktime", bt])
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::piped())
                        .spawn()
                        .unwrap()
                })
                .collect();
            let mut times: Vec<f64> = vec![];
            for c in children {
                let o = c.wait_with_output().unwrap();
                assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
                times.extend(
                    serde_json::from_slice::<Vec<u64>>(&o.stdout)
                        .unwrap()
                        .into_iter()
                        .map(|t| t as f64),
                );
            }
            by_setting[i].extend(times.iter());
            round_medians[i] = median(&mut times);
        }
        pair_ratios.push(round_medians[0] / round_medians[1]);
        println!(
            "round {round}: blocktime 0 {:.0} ms, 200 ms {:.0} ms",
            round_medians[0], round_medians[1]
        );
    }
    let stat = |v: &mut Vec<f64>| (median(v), *v.first().unwrap(), *v.last().unwrap());
    let (m0, lo0, hi0) = stat(&mut by_setting[0]);
    let (md, lod, hid) = stat(&mut by_setting[1]);
    let paired = (median(&mut pair_ratios) - 1.0) * 100.0;
    let slowdown = (m0 / md - 1.0) * 100.0;
    println!(
        "blocktime 0:       median {m0:.0} ms (min {lo0:.0}, max {hi0:.0}) over {} calls",
        by_setting[0].len()
    );
    println!(
        "libomp 200 ms:     median {md:.0} ms (min {lod:.0}, max {hid:.0}) over {} calls",
        by_setting[1].len()
    );
    println!("slowdown of blocktime 0: {slowdown:+.1} % (median of calls), {paired:+.1} % (median of paired rounds); limit {max} % (single process only)");
    procs > 1 || slowdown <= max
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--child") {
        child(&args);
    } else if !parent(&args) {
        std::process::exit(1);
    }
}
