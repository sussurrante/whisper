//! ticket 16's long-running-worker check, re-run under the beam-5 Decoding profile with
//! OpenMP on (#37, ADR 0010): 200 jobs on one Loaded model keep RSS and the thread count
//! flat, and every job gives the first job's Transcript. Model-backed and slow (minutes),
//! so `#[ignore]`d; CI runs it.
mod support;
use std::time::Instant;
use support::*;
use sussurrante_whisper_core::{Adapter, Call, Model};

#[cfg(target_os = "linux")]
fn status(key: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap_or_else(|| panic!("no {key} in /proc/self/status"))
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .parse()
        .unwrap()
}

/// What the PHP suite's 200-run check allows: observed noise is 4 to 16 kB, a leak of one
/// small allocation per job would be hundreds of kB over 160 jobs.
#[cfg(target_os = "linux")]
const BOUND_KB: i64 = 512;

// Linux only: it reads RSS and the thread count from /proc (the 200-job flatness is #37's
// measurement on Linux x86-64; the other targets run the PHP suite's 200-run check).
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch; takes minutes"]
fn two_hundred_jobs_under_beam_5_keep_rss_and_threads_flat() {
    let model = Model::load(&base_model()).unwrap();
    let wav = jfk_wav();
    let options = r#"{"threads":4}"#;
    let run = || {
        model.transcribe_file(
            &wav,
            options,
            Call {
                adapter: Adapter::Library,
                started: Instant::now(),
                load_ms: None,
            },
        )
    };
    let transcript = |env: &str| {
        let v: serde_json::Value = serde_json::from_str(env).unwrap();
        assert_eq!(v["ok"], true, "{env}");
        serde_json::to_string(&v["result"]).unwrap()
    };
    let first = transcript(&run());
    assert!(first.contains("segments"), "{first}");

    let (mut rss, mut threads) = (vec![], vec![]);
    for job in 2..=200 {
        assert_eq!(
            transcript(&run()),
            first,
            "job {job} gave a different Transcript"
        );
        if job % 20 == 0 {
            rss.push(status("VmRSS") as i64);
            threads.push(status("Threads"));
        }
    }
    eprintln!("RSS kB at jobs 20..200: {rss:?}\nthreads at jobs 20..200: {threads:?}");
    // From job 40: the first call has grown the beam's KV caches (ADR 0010) and the runtime's
    // team exists.
    let growth = rss[rss.len() - 1] - rss[1];
    assert!(
        growth.abs() < BOUND_KB,
        "RSS moved {growth} kB between job 40 and job 200"
    );
    assert!(
        threads.iter().all(|t| *t == threads[0]),
        "the thread count moved: {threads:?}"
    );
}
