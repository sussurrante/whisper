//! The summariser is pure: records in, statistics and a table out. Test through its public
//! interface (`parse`, `summarise`, `render`, `publishable`), never its internals.
use bench::{parse, publishable, render, summarise, text_disagreements, Group};
use serde_json::{json, Value};

fn host(machine: Option<&str>, indicative: bool) -> Value {
    json!({
        "machine": machine, "indicative": indicative, "ci": false,
        "cpu_model": "Test CPU @ 3.0GHz", "os": "Linux", "kernel": "6.8.0",
        "cores": 8, "affinity_cores": 8, "load1_before": 0.05, "runtime": "rustc 1.100",
        "target": "linux-x86_64-v3", "core_version": "0.0.0", "engine_commit": "96ec4d98"
    })
}

#[allow(clippy::too_many_arguments)]
fn rec(
    adapter: &str,
    mode: &str,
    model: &str,
    fixture: &str,
    wall: f64,
    core: u64,
    load: Option<u64>,
    repeat: u32,
    h: Value,
) -> String {
    let diag = if adapter == "whisper-cli" {
        Value::Null
    } else {
        json!({"adapter": adapter, "target": "linux-x86_64-v3", "core_version": "0.0.0",
               "engine_commit": "96ec4d98", "threads": 4, "available_cores": 8,
               "load_ms": load, "decode_ms": 10, "inference_ms": core.saturating_sub(30 + load.unwrap_or(0)), "core_ms": core})
    };
    json!({
        "kind": "bench", "package": if adapter == "whisper-cli" { "whisper-cli" } else { "core" },
        "adapter": adapter, "mode": mode, "model": model, "fixture": fixture,
        "duration_ms": 10_000, "threads": 4, "repeat": repeat, "wall_ms": wall,
        "cpu_ms": wall * 3.0, "peak_rss_kb": 400_000, "rss_before_load_kb": 20_000,
        "diag": diag, "host": h
    })
    .to_string()
}

fn lines(v: &[String]) -> String {
    v.join("\n") + "\n"
}

fn find<'a>(gs: &'a [Group], adapter: &str, mode: &str) -> &'a Group {
    gs.iter()
        .find(|g| g.adapter == adapter && g.mode == mode)
        .expect("group")
}

#[test]
fn median_min_max_over_repeats_and_package_overhead_is_wall_minus_core_ms() {
    let h = host(None, true);
    // wall 1000..1004 (median 1002), core_ms 990 each: overhead median 12.
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1000.0 + i as f64,
                990,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    let gs = summarise(&parse(&lines(&recs)).unwrap());
    let g = find(&gs, "ffi", "loaded");
    assert_eq!(g.n, 5);
    assert_eq!(g.wall_ms.median, 1002.0);
    assert_eq!((g.wall_ms.min, g.wall_ms.max), (1000.0, 1004.0));
    assert_eq!(g.package_overhead_ms.as_ref().unwrap().median, 12.0);
    assert_eq!(g.package_overhead_ms.as_ref().unwrap().min, 10.0);
}

#[test]
fn even_count_median_is_the_mean_of_the_middle_two() {
    let h = host(None, true);
    let recs: Vec<String> = [10.0, 20.0, 30.0, 100.0]
        .iter()
        .enumerate()
        .map(|(i, w)| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                *w,
                5,
                None,
                i as u32,
                h.clone(),
            )
        })
        .collect();
    let gs = summarise(&parse(&lines(&recs)).unwrap());
    assert_eq!(find(&gs, "ffi", "loaded").wall_ms.median, 25.0);
}

#[test]
fn rtf_is_wall_over_audio_duration_and_only_for_a_loaded_model() {
    let h = host(None, true);
    let loaded = rec(
        "ffi",
        "loaded",
        "tiny",
        "en_clean",
        2500.0,
        2490,
        None,
        0,
        h.clone(),
    );
    let first = rec(
        "ffi",
        "first",
        "tiny",
        "en_clean",
        3500.0,
        3490,
        Some(900),
        0,
        h,
    );
    let gs = summarise(&parse(&lines(&[loaded, first])).unwrap());
    assert_eq!(find(&gs, "ffi", "loaded").rtf.unwrap(), 0.25);
    assert!(
        find(&gs, "ffi", "first").rtf.is_none(),
        "RTF is a Loaded-model figure"
    );
    assert_eq!(
        find(&gs, "ffi", "first").load_ms.as_ref().unwrap().median,
        900.0
    );
}

#[test]
fn the_unaccounted_core_time_is_its_own_line() {
    // core_ms - (load + decode + inference): JSON parsing, annotation filter, lock wait.
    let h = host(None, true);
    let r = rec(
        "library", "loaded", "tiny", "en_clean", 1000.0, 1000, None, 0, h,
    );
    let gs = summarise(&parse(&lines(&[r])).unwrap());
    assert_eq!(
        find(&gs, "library", "loaded")
            .core_residual_ms
            .as_ref()
            .unwrap()
            .median,
        20.0
    );
}

#[test]
fn whisper_cli_has_no_package_overhead_and_is_the_baseline_delta() {
    let h = host(None, true);
    let mut v = vec![];
    for i in 0..5 {
        v.push(rec(
            "process",
            "first",
            "tiny",
            "en_clean",
            1300.0,
            1200,
            Some(200),
            i,
            h.clone(),
        ));
        v.push(rec(
            "whisper-cli",
            "first",
            "tiny",
            "en_clean",
            1250.0,
            0,
            None,
            i,
            h.clone(),
        ));
    }
    let gs = summarise(&parse(&lines(&v)).unwrap());
    let cli = find(&gs, "whisper-cli", "first");
    assert!(cli.package_overhead_ms.is_none());
    let p = find(&gs, "process", "first");
    assert_eq!(p.package_overhead_ms.as_ref().unwrap().median, 100.0);
    assert_eq!(
        p.vs_whisper_cli_ms,
        Some(50.0),
        "wall delta against whisper-cli, same model/fixture/threads"
    );
}

#[test]
fn a_group_is_keyed_by_model_fixture_threads_and_adapter() {
    let h = host(None, true);
    let v = vec![
        rec(
            "ffi",
            "loaded",
            "tiny",
            "en_clean",
            1.0,
            1,
            None,
            0,
            h.clone(),
        ),
        rec(
            "ffi",
            "loaded",
            "base",
            "en_clean",
            1.0,
            1,
            None,
            0,
            h.clone(),
        ),
        rec("process", "loaded", "tiny", "en_clean", 1.0, 1, None, 0, h),
    ];
    assert_eq!(summarise(&parse(&lines(&v)).unwrap()).len(), 3);
}

#[test]
fn queue_throughput_is_one_figure_per_independent_window_with_median_min_max() {
    // Two independent windows of 2 workers each running one 180 s job: window 0 takes 180 s
    // (360 s of audio: 2.0x), window 1 takes 360 s (1.0x). Median 1.5, min 1.0, max 2.0.
    let h = host(Some("box"), false);
    let mut v = vec![];
    for (run, wall_ms, start) in [(0u32, 180_000u64, 1_000_000u64), (1, 360_000, 9_000_000)] {
        for w in 0..2u32 {
            let mut r: Value = serde_json::from_str(&rec(
                "ffi",
                "loaded",
                "base",
                "en_long_3m",
                wall_ms as f64,
                179_000,
                None,
                0,
                h.clone(),
            ))
            .unwrap();
            r["duration_ms"] = json!(180_000);
            r["queue"] = json!({"workers": 2, "worker": w, "run": run});
            r["start_unix_ms"] = json!(start);
            r["end_unix_ms"] = json!(start + wall_ms);
            v.push(r.to_string());
        }
    }
    let gs = summarise(&parse(&lines(&v)).unwrap());
    let g = &gs[0];
    assert_eq!(g.workers, Some(2));
    assert_eq!(g.windows, 2);
    let t = g.audio_hours_per_hour.as_ref().unwrap();
    assert_eq!((t.median, t.min, t.max), (1.5, 1.0, 2.0));
}

#[test]
fn many_workers_in_one_window_are_one_repeat_not_five() {
    let h = host(Some("box"), false);
    let mut v: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "whisper-cli",
                "first",
                "base",
                "en_long_3m",
                1.0,
                0,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    for w in 0..5u32 {
        let mut r: Value = serde_json::from_str(&rec(
            "ffi",
            "loaded",
            "base",
            "en_long_3m",
            1.0,
            1,
            None,
            0,
            h.clone(),
        ))
        .unwrap();
        r["queue"] = json!({"workers": 5, "worker": w, "run": 0});
        r["start_unix_ms"] = json!(1000);
        r["end_unix_ms"] = json!(2000);
        v.push(r.to_string());
    }
    let problems = publishable(&parse(&lines(&v)).unwrap());
    assert!(
        problems
            .iter()
            .any(|p| p.contains("5 repeats") && p.contains("queue")),
        "{problems:?}"
    );
}

#[test]
fn the_sizing_table_says_what_its_peak_rss_column_is_and_adds_a_per_model_peak() {
    let h = host(None, true);
    let mut v = vec![];
    for (fixture, rss) in [("en_clean", 300_000u64), ("en_long_3m", 500_000)] {
        let mut r: Value = serde_json::from_str(&rec(
            "ffi",
            "loaded",
            "tiny",
            fixture,
            1000.0,
            990,
            None,
            0,
            h.clone(),
        ))
        .unwrap();
        r["peak_rss_kb"] = json!(rss);
        v.push(r.to_string());
    }
    let md = render(&parse(&lines(&v)).unwrap());
    assert!(md.contains("process peak so far"), "{md}");
    assert!(md.contains("Peak RSS per model and adapter"), "{md}");
    assert!(
        md.contains("| tiny | ffi | 488 |"),
        "500000 KiB is 488 MiB: {md}"
    );
}

#[test]
fn an_unnamed_or_indicative_run_is_not_publishable() {
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                host(None, true),
            )
        })
        .collect();
    let problems = publishable(&parse(&lines(&recs)).unwrap());
    assert!(
        problems.iter().any(|p| p.contains("named hardware")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("indicative")),
        "{problems:?}"
    );
}

#[test]
fn fewer_than_five_repeats_is_not_publishable() {
    let recs: Vec<String> = (0..4)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                host(Some("box"), false),
            )
        })
        .collect();
    let problems = publishable(&parse(&lines(&recs)).unwrap());
    assert!(
        problems.iter().any(|p| p.contains("5 repeats")),
        "{problems:?}"
    );
}

#[test]
fn a_named_idle_run_with_five_repeats_and_one_engine_commit_is_publishable() {
    let mut recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                host(Some("box"), false),
            )
        })
        .collect();
    recs.extend((0..5).map(|i| {
        rec(
            "whisper-cli",
            "first",
            "tiny",
            "en_clean",
            1.0,
            0,
            None,
            i,
            host(Some("box"), false),
        )
    }));
    assert_eq!(
        publishable(&parse(&lines(&recs)).unwrap()),
        Vec::<String>::new()
    );
}

#[test]
fn records_that_disagree_on_the_engine_commit_are_not_publishable() {
    let mut a: Value = serde_json::from_str(&rec(
        "ffi",
        "loaded",
        "tiny",
        "en_clean",
        1.0,
        1,
        None,
        0,
        host(Some("box"), false),
    ))
    .unwrap();
    a["diag"]["engine_commit"] = json!("deadbeef");
    let mut v: Vec<String> = (1..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                host(Some("box"), false),
            )
        })
        .collect();
    v.push(a.to_string());
    let problems = publishable(&parse(&lines(&v)).unwrap());
    assert!(
        problems.iter().any(|p| p.contains("engine commit")),
        "{problems:?}"
    );
}

#[test]
fn a_busy_machine_is_not_publishable() {
    let mut h = host(Some("box"), false);
    h["load1_before"] = json!(3.2);
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    let problems = publishable(&parse(&lines(&recs)).unwrap());
    assert!(problems.iter().any(|p| p.contains("idle")), "{problems:?}");
}

#[test]
fn a_ci_run_is_never_publishable() {
    let mut h = host(Some("runner"), false);
    h["ci"] = json!(true);
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    let problems = publishable(&parse(&lines(&recs)).unwrap());
    assert!(problems.iter().any(|p| p.contains("CI")), "{problems:?}");
}

#[test]
fn the_table_carries_hardware_engine_commit_and_the_indicative_banner() {
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1000.0,
                990,
                None,
                i,
                host(None, true),
            )
        })
        .collect();
    let md = render(&parse(&lines(&recs)).unwrap());
    assert!(md.contains("INDICATIVE"), "{md}");
    assert!(md.contains("Test CPU @ 3.0GHz"), "{md}");
    assert!(md.contains("96ec4d98"), "{md}");
    assert!(md.contains("linux-x86_64-v3"), "{md}");
    assert!(md.contains("Package overhead"), "{md}");
    assert!(!md.to_lowercase().contains("faster"), "no speed claims");
    let lower = md.to_lowercase();
    for avoided in [
        "cold start",
        "cold run",
        "warm model",
        "warm/cold",
        "warm run",
    ] {
        assert!(!lower.contains(avoided), "glossary _Avoid_: {avoided}");
    }
    assert!(
        md.contains("page cache"),
        "the report says model files are read from a warm page cache"
    );
    assert!(md.contains("Loaded model") && md.contains("First transcription"));
}

#[test]
fn a_named_run_is_rendered_under_its_machine_name_without_the_banner() {
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1000.0,
                990,
                None,
                i,
                host(Some("Hetzner AX42"), false),
            )
        })
        .collect();
    let md = render(&parse(&lines(&recs)).unwrap());
    assert!(md.contains("Hetzner AX42"), "{md}");
    assert!(!md.contains("INDICATIVE"), "{md}");
}

#[test]
fn a_malformed_record_is_an_error_naming_its_line() {
    let e = parse("{\"kind\":\"bench\"}\n").unwrap_err();
    assert!(e.contains("line 1"), "{e}");
}

#[test]
fn under_ffi_the_sdk_loads_the_model_before_the_core_call_so_the_load_is_not_package_overhead() {
    // The PHP SDK loads the model itself and the core sees it loaded: core_ms excludes the load,
    // and `load_ms` is the SDK's own measurement. wall 1010 = load 200 + core 800 + overhead 10.
    let h = host(None, true);
    let mut r: Value = serde_json::from_str(&rec(
        "ffi",
        "first",
        "tiny",
        "en_clean",
        1010.0,
        800,
        Some(200),
        0,
        h,
    ))
    .unwrap();
    r["diag"]["decode_ms"] = json!(100);
    r["diag"]["inference_ms"] = json!(690);
    let gs = summarise(&parse(&lines(&[r.to_string()])).unwrap());
    let g = find(&gs, "ffi", "first");
    assert_eq!(g.package_overhead_ms.as_ref().unwrap().median, 10.0);
    assert_eq!(
        g.core_residual_ms.as_ref().unwrap().median,
        10.0,
        "800 - (100 + 690), the load is not in core_ms"
    );
}

#[test]
fn under_the_library_and_process_adapters_core_ms_includes_the_load() {
    // wall 1300 = core 1200 (load 200 inside) + overhead 100.
    let h = host(None, true);
    let mut r: Value = serde_json::from_str(&rec(
        "process",
        "first",
        "tiny",
        "en_clean",
        1300.0,
        1200,
        Some(200),
        0,
        h,
    ))
    .unwrap();
    r["diag"]["decode_ms"] = json!(100);
    r["diag"]["inference_ms"] = json!(890);
    let gs = summarise(&parse(&lines(&[r.to_string()])).unwrap());
    let g = find(&gs, "process", "first");
    assert_eq!(g.package_overhead_ms.as_ref().unwrap().median, 100.0);
    assert_eq!(
        g.core_residual_ms.as_ref().unwrap().median,
        10.0,
        "1200 - (200 + 100 + 890)"
    );
}

fn with_text(adapter: &str, text: &str) -> String {
    let mut r: Value = serde_json::from_str(&rec(
        adapter,
        "first",
        "tiny",
        "en_clean",
        1.0,
        1,
        None,
        0,
        host(None, true),
    ))
    .unwrap();
    r["text"] = json!(text);
    r.to_string()
}

#[test]
fn texts_that_differ_only_in_case_and_punctuation_agree() {
    let v = vec![
        with_text("ffi", "Ask not what your country can do for you."),
        with_text("whisper-cli", " ask not what your country can do for you"),
    ];
    assert_eq!(
        text_disagreements(&parse(&lines(&v)).unwrap()),
        Vec::<String>::new()
    );
}

#[test]
fn a_baseline_that_decodes_differently_is_reported() {
    // ADR 0010: the baseline only means something if it produces the core's text.
    let v = vec![
        with_text("ffi", "ask not what your country can do for you"),
        with_text("whisper-cli", "ask what your country can do"),
    ];
    let d = text_disagreements(&parse(&lines(&v)).unwrap());
    assert_eq!(d.len(), 1, "{d:?}");
    assert!(
        d[0].contains("whisper-cli") && d[0].contains("en_clean"),
        "{d:?}"
    );
    let problems = publishable(&parse(&lines(&v)).unwrap());
    assert!(problems.iter().any(|p| p.contains("text")), "{problems:?}");
    assert!(render(&parse(&lines(&v)).unwrap()).contains("Text disagreement"));
}

#[test]
fn the_report_lists_fixture_provenance_and_what_was_not_measured() {
    let mut h = host(None, true);
    h["fixtures"] = json!({"en_long_3m": {"sha256": "abc123", "duration_ms": 180000, "provenance": "synthetic: en_clean repeated to 180 s"}});
    h["skipped"] = json!(["fixture it_30s: it_30s could not be fetched"]);
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1000.0,
                990,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    let md = render(&parse(&lines(&recs)).unwrap());
    assert!(
        md.contains("synthetic: en_clean repeated to 180 s") && md.contains("abc123"),
        "{md}"
    );
    assert!(
        md.contains("Not measured") && md.contains("it_30s could not be fetched"),
        "{md}"
    );
}

#[test]
fn a_synthetic_fixture_is_never_publishable() {
    let mut h = host(Some("box"), false);
    h["fixtures"] =
        json!({"en_long_3m": {"sha256": "a", "duration_ms": 1, "provenance": "synthetic: x"}});
    let mut v: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    v.extend((0..5).map(|i| {
        rec(
            "whisper-cli",
            "first",
            "tiny",
            "en_clean",
            1.0,
            0,
            None,
            i,
            h.clone(),
        )
    }));
    let problems = publishable(&parse(&lines(&v)).unwrap());
    assert!(
        problems.iter().any(|p| p.contains("synthetic")),
        "{problems:?}"
    );
}

#[test]
fn the_report_shows_the_pinning_and_cpu_time() {
    let mut h = host(None, true);
    h["affinity_list"] = json!("0-7");
    let recs: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1000.0,
                990,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    let md = render(&parse(&lines(&recs)).unwrap());
    assert!(md.contains("`0-7`"), "{md}");
    assert!(
        md.contains("CPU ms") && md.contains("3000"),
        "cpu_ms is 3 x wall in the helper: {md}"
    );
}

/// Records that pass every other check, with `fixtures` as the host's fixture facts.
fn publishable_records(fixtures: Value) -> Vec<bench::Record> {
    let mut h = host(Some("box"), false);
    h["fixtures"] = fixtures;
    let mut v: Vec<String> = (0..5)
        .map(|i| {
            rec(
                "ffi",
                "loaded",
                "tiny",
                "en_clean",
                1.0,
                1,
                None,
                i,
                h.clone(),
            )
        })
        .collect();
    v.extend((0..5).map(|i| {
        rec(
            "whisper-cli",
            "first",
            "tiny",
            "en_clean",
            1.0,
            0,
            None,
            i,
            h.clone(),
        )
    }));
    parse(&lines(&v)).unwrap()
}

fn pinned_fixture() -> Value {
    json!({
        "sha256": "a".repeat(64), "duration_ms": 180_000, "provenance": "pinned",
        "source_url": "https://archive.org/download/x/x.mp3",
        "source_sha256": "b".repeat(64),
        "licence": "LibriVox: public domain in the USA"
    })
}

#[test]
fn a_pinned_fixture_with_its_source_and_licence_is_publishable() {
    let problems = publishable(&publishable_records(json!({
        "en_clean": {"sha256": "c", "duration_ms": 11_000, "provenance": "fetched"},
        "en_long_3m": pinned_fixture(),
        "en_long_3m_mp3": {"sha256": "d", "duration_ms": 180_000, "provenance": "derived"}
    })));
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_real_fixture_without_a_recorded_source_and_licence_is_not_publishable() {
    for field in ["source_url", "source_sha256", "licence"] {
        let mut f = pinned_fixture();
        f.as_object_mut().unwrap().remove(field);
        let problems = publishable(&publishable_records(json!({"it_30s": f})));
        assert!(
            problems
                .iter()
                .any(|p| p.contains("it_30s") && p.contains(field)),
            "missing {field}: {problems:?}"
        );
    }
    let mut f = pinned_fixture();
    f["source_url"] = json!("http://example.org/a.mp3");
    f["source_sha256"] = json!("not a hash");
    let problems = publishable(&publishable_records(json!({"it_30s": f})));
    assert!(problems.iter().any(|p| p.contains("https")), "{problems:?}");
    assert!(
        problems.iter().any(|p| p.contains("SHA-256")),
        "{problems:?}"
    );
}

#[test]
fn a_fixture_of_unknown_provenance_is_not_publishable() {
    let problems = publishable(&publishable_records(json!({
        "en_long_3m": {"sha256": "a", "duration_ms": 1, "provenance": "hand-placed"}
    })));
    assert!(
        problems
            .iter()
            .any(|p| p.contains("en_long_3m") && p.contains("provenance")),
        "{problems:?}"
    );
}

#[test]
fn the_report_names_the_source_and_licence_of_a_pinned_fixture() {
    let md = render(&publishable_records(
        json!({"en_long_3m": pinned_fixture()}),
    ));
    assert!(
        md.contains("https://archive.org/download/x/x.mp3")
            && md.contains(&"b".repeat(64))
            && md.contains("LibriVox: public domain in the USA"),
        "{md}"
    );
}

#[test]
fn the_report_says_when_a_pinned_wav_differs_from_the_plans_reference() {
    let mut f = pinned_fixture();
    f["matches_reference_wav"] = json!(false);
    let md = render(&publishable_records(json!({"en_long_3m": f})));
    assert!(
        md.contains("en_long_3m: the WAV differs from the plan's reference hash"),
        "{md}"
    );
    let mut f = pinned_fixture();
    f["matches_reference_wav"] = json!(true);
    let md = render(&publishable_records(json!({"en_long_3m": f})));
    assert!(!md.contains("differs from the plan's reference"), "{md}");
}

// The MP3 gate (#48 follow-up, 2026-12-23): on an encoded (derived) fixture the baseline decodes
// the MP3 itself and gets 16-bit samples that differ from the core's by rounding, so its text
// may differ. The core adapters must still produce the same text, and a WAV fixture stays strict.

const SENTENCE: &str = "ask not what your country can do for you";

/// Five records per adapter on one tiny cell of `fixture` (given as `provenance`), each adapter
/// with its own text, on named idle hardware: publishable unless the texts say otherwise.
fn gate_records(fixture: &str, provenance: &str, texts: &[(&str, &str)]) -> Vec<bench::Record> {
    let mut h = host(Some("box"), false);
    h["fixtures"] = json!({ fixture: {"sha256": "a".repeat(64), "duration_ms": 10_000, "provenance": provenance} });
    let mut v = Vec::new();
    for (adapter, text) in texts {
        for i in 0..5 {
            let mut r: Value = serde_json::from_str(&rec(
                adapter,
                "first",
                "tiny",
                fixture,
                1.0,
                1,
                None,
                i,
                h.clone(),
            ))
            .unwrap();
            r["text"] = json!(text);
            v.push(r.to_string());
        }
    }
    parse(&lines(&v)).unwrap()
}

const ONE_WORD_OFF: &str = "ask not what your county can do for you";

#[test]
fn core_adapters_that_disagree_on_an_mp3_still_refuse_publication() {
    let rs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[
            ("library", SENTENCE),
            ("ffi", SENTENCE),
            ("process", ONE_WORD_OFF),
            ("whisper-cli", SENTENCE),
        ],
    );
    let problems = publishable(&rs);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("text disagreement") && p.contains("en_long_3m_mp3")),
        "{problems:?}"
    );
}

#[test]
fn a_baseline_that_differs_on_an_mp3_only_publishes_and_the_report_states_the_difference() {
    let rs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[
            ("library", SENTENCE),
            ("ffi", SENTENCE),
            ("process", SENTENCE),
            ("whisper-cli", ONE_WORD_OFF),
        ],
    );
    assert_eq!(publishable(&rs), Vec::<String>::new());
    let md = render(&rs);
    assert!(
        md.contains("1 of 9 words differ"),
        "the measured difference is stated:\n{md}"
    );
    assert!(md.contains("tiny") && md.contains("threads=4"), "{md}");
    assert!(
        md.contains("differ from the core's by rounding; texts are not expected to be identical"),
        "{md}"
    );
    assert!(!md.contains("Text disagreement"), "{md}");
}

#[test]
fn a_baseline_that_differs_on_a_wav_still_refuses_publication() {
    let rs = gate_records(
        "en_clean",
        "fetched",
        &[
            ("library", SENTENCE),
            ("ffi", SENTENCE),
            ("process", SENTENCE),
            ("whisper-cli", ONE_WORD_OFF),
        ],
    );
    let problems = publishable(&rs);
    assert!(
        problems.iter().any(|p| p.contains("text disagreement")),
        "{problems:?}"
    );
}

#[test]
fn the_baseline_is_not_compared_for_time_on_an_mp3() {
    for (fixture, provenance, compared) in [
        ("en_long_3m_mp3", "derived", false),
        ("en_clean", "fetched", true),
    ] {
        let rs = gate_records(
            fixture,
            provenance,
            &[("ffi", SENTENCE), ("whisper-cli", SENTENCE)],
        );
        let g = summarise(&rs);
        let ffi = g.iter().find(|g| g.adapter == "ffi").unwrap();
        assert_eq!(ffi.vs_whisper_cli_ms.is_some(), compared, "{fixture}");
    }
}

#[test]
fn the_word_difference_counts_edits_over_the_cores_words() {
    use bench::baseline_text_differences;
    let rs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[
            ("ffi", "One, two three four five."),
            // one substitution, one deletion, one insertion at the end
            ("whisper-cli", "one 3 four five six"),
        ],
    );
    let d = baseline_text_differences(&rs);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!((d[0].differing_words, d[0].total_words), (3, 5), "{d:?}");
    assert_eq!(
        (d[0].model.as_str(), d[0].fixture.as_str(), d[0].threads),
        ("tiny", "en_long_3m_mp3", 4)
    );
}

#[test]
fn spacing_and_punctuation_around_words_do_not_count_as_differences() {
    use bench::baseline_text_differences;
    let rs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[
            ("ffi", "She told Jim. Her coat -- the old one."),
            ("whisper-cli", "She told Jim—her coat, the old one"),
        ],
    );
    let d = baseline_text_differences(&rs);
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!((d[0].differing_words, d[0].total_words), (0, 8), "{d:?}");
}

#[test]
fn every_compared_encoded_cell_is_reported_including_the_identical_ones() {
    let rs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[("library", SENTENCE), ("whisper-cli", SENTENCE)],
    );
    assert_eq!(publishable(&rs), Vec::<String>::new());
    let md = render(&rs);
    assert!(
        md.contains("tiny en_long_3m_mp3 threads=4: identical to the core's text"),
        "{md}"
    );
}

#[test]
fn the_report_says_the_comparison_ignores_case_spacing_and_punctuation() {
    let rs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[("ffi", SENTENCE), ("whisper-cli", ONE_WORD_OFF)],
    );
    let md = render(&rs);
    assert!(
        md.contains("ignoring case, spacing and punctuation"),
        "{md}"
    );
}

#[test]
fn a_derived_fixture_that_is_a_wav_file_is_not_publishable() {
    let mut recs = gate_records(
        "en_long_3m_mp3",
        "derived",
        &[("ffi", SENTENCE), ("whisper-cli", ONE_WORD_OFF)],
    );
    assert_eq!(publishable(&recs), Vec::<String>::new());
    for r in recs.iter_mut() {
        r.host
            .fixtures
            .get_mut("en_long_3m_mp3")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("file".into(), json!("en_long_3m.WAV"));
    }
    let problems = publishable(&recs);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("en_long_3m_mp3") && p.contains(".wav")),
        "{problems:?}"
    );
}
