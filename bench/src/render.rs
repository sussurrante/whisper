use crate::record::Record;
use crate::summary::{baseline_text_differences, summarise, text_disagreements, Group, Stat};
use std::fmt::Write;

fn ms(s: &Option<Stat>) -> String {
    s.as_ref().map_or("-".into(), |s| {
        format!("{:.0} ({:.0}–{:.0})", s.median, s.min, s.max)
    })
}

fn mb(kb: Option<u64>) -> String {
    kb.map_or("-".into(), |k| format!("{:.0}", k as f64 / 1024.0))
}

/// The report: a header that attaches the hardware and the engine commit, then the tables.
/// Median with (min–max) over the repeats, in milliseconds unless stated.
pub fn render(records: &[Record]) -> String {
    let groups = summarise(records);
    let h = &records.first().expect("records").host;
    let mut s = String::new();
    let indicative = records
        .iter()
        .any(|r| r.host.indicative || r.host.machine.as_deref().is_none_or(str::is_empty));
    writeln!(s, "# Benchmark results\n").unwrap();
    if indicative {
        writeln!(s, "> **INDICATIVE: not for publication.** This run is not a published run (it was not made on named, idle hardware as a published run, or it is a CI smoke run). Do not quote these figures.\n").unwrap();
    }
    writeln!(s, "| | |\n|---|---|").unwrap();
    writeln!(
        s,
        "| Machine | {} |",
        h.machine.as_deref().unwrap_or("(unnamed)")
    )
    .unwrap();
    writeln!(s, "| CPU | {} |", h.cpu_model).unwrap();
    writeln!(
        s,
        "| Cores | {} in the machine, {} in the affinity mask (`{}`) |",
        h.cores,
        h.affinity_cores.map_or("?".into(), |a| a.to_string()),
        h.affinity_list.as_deref().unwrap_or("?")
    )
    .unwrap();
    writeln!(s, "| OS, kernel | {} {} |", h.os, h.kernel).unwrap();
    writeln!(s, "| Target | {} |", h.target).unwrap();
    writeln!(s, "| Native core version | {} |", h.core_version).unwrap();
    writeln!(s, "| Engine commit | {} |", h.engine_commit).unwrap();
    writeln!(s, "| Host runtime | {} |", h.runtime).unwrap();
    writeln!(
        s,
        "| Load average before the run | {} |",
        h.load1_before.map_or("?".into(), |l| format!("{l:.2}"))
    )
    .unwrap();
    writeln!(s, "\nA First transcription loads its model (the load is in its time); a transcription on a Loaded model does not. Times are the median over the repeats, with (min–max). Model files are read from a warm page cache: page-cache coldness is never measured. `whisper-cli` is the engine's own CLI built from the same engine commit.\n").unwrap();

    if !h.fixtures.is_empty() {
        writeln!(
            s,
            "\n| Fixture | Duration | Provenance | SHA-256 |\n|---|---|---|---|"
        )
        .unwrap();
        for (name, f) in &h.fixtures {
            writeln!(
                s,
                "| {name} | {} s | {} | `{}` |",
                f["duration_ms"].as_u64().unwrap_or(0) as f64 / 1000.0,
                f["provenance"].as_str().unwrap_or("?"),
                f["sha256"].as_str().unwrap_or("?")
            )
            .unwrap();
        }
        writeln!(s).unwrap();
        let pinned: Vec<_> = h
            .fixtures
            .iter()
            .filter(|(_, f)| f["source_url"].is_string())
            .collect();
        if !pinned.is_empty() {
            writeln!(
                s,
                "Pinned fixtures are cut from a public recording (the source's SHA-256 is verified before every cut):\n\n| Fixture | Source | Source SHA-256 | Licence |\n|---|---|---|---|"
            )
            .unwrap();
            for (name, f) in pinned {
                writeln!(
                    s,
                    "| {name} | {} | `{}` | {} |",
                    f["source_url"].as_str().unwrap_or("?"),
                    f["source_sha256"].as_str().unwrap_or("?"),
                    f["licence"].as_str().unwrap_or("?")
                )
                .unwrap();
            }
            writeln!(s).unwrap();
            for (name, _) in h
                .fixtures
                .iter()
                .filter(|(_, f)| f["matches_reference_wav"] == false)
            {
                writeln!(s, "> Fixture {name}: the WAV differs from the plan's reference hash (cut with another ffmpeg than 6.1.1); its SHA-256 above is what was measured.\n").unwrap();
            }
        }
    }
    if !h.skipped.is_empty() {
        writeln!(s, "**Not measured:**\n").unwrap();
        for k in &h.skipped {
            writeln!(s, "- {k}").unwrap();
        }
        writeln!(s).unwrap();
    }
    for d in text_disagreements(records) {
        writeln!(s, "> **Text disagreement** (the adapters did not produce the same text, so this cell is not like for like): {d}\n").unwrap();
    }
    let differences = baseline_text_differences(records);
    if !differences.is_empty() {
        writeln!(s, "**Baseline text on encoded fixtures.** `whisper-cli` decodes the MP3 itself and receives 16-bit samples that differ from the core's by rounding; texts are not expected to be identical. The three core adapters produce the same text on these cells (compared ignoring case, spacing and punctuation) (otherwise the run is refused). The baseline's time on these fixtures is not compared with the core's (the `wall vs whisper-cli` column reads `not comparable`).\n").unwrap();
        for d in &differences {
            if d.differing_words == 0 {
                writeln!(
                    s,
                    "- {} {} threads={}: identical to the core's text (ignoring case, spacing and punctuation)",
                    d.model, d.fixture, d.threads
                )
                .unwrap();
            } else {
                writeln!(
                    s,
                    "- {} {} threads={}: {} of {} words differ from the core's text (word-level edit distance, ignoring case, spacing and punctuation)",
                    d.model, d.fixture, d.threads, d.differing_words, d.total_words
                )
                .unwrap();
            }
        }
        writeln!(s).unwrap();
    }
    let table = |s: &mut String,
                 title: &str,
                 note: &str,
                 mode: &str,
                 f: &dyn Fn(&Group) -> Vec<String>,
                 head: &str| {
        let rows: Vec<&Group> = groups
            .iter()
            .filter(|g| g.mode == mode && g.workers.is_none())
            .collect();
        if rows.is_empty() {
            return;
        }
        writeln!(s, "## {title}\n\n{note}\n\n{head}").unwrap();
        writeln!(s, "{}", "|---".repeat(head.matches('|').count() - 1) + "|").unwrap();
        for g in rows {
            writeln!(s, "| {} |", f(g).join(" | ")).unwrap();
        }
        writeln!(s).unwrap();
    };
    table(
        &mut s,
        "Sizing on a Loaded model",
        "Real-time factor = host wall time ÷ the audio's duration. The peak RSS column is the process's maximum up to that cell (`ru_maxrss` never falls, so a later cell includes an earlier, larger one); the per-model peaks below are the honest figures.",
        "loaded",
        &|g| vec![g.model.clone(), g.fixture.clone(), format!("{}", g.threads), g.adapter.clone(), g.n.to_string(), ms(&Some(g.wall_ms.clone())), ms(&g.cpu_ms), g.rtf.map_or("-".into(), |r| format!("{r:.3}")), mb(g.peak_rss_kb)],
        "| model | fixture | threads | adapter | n | wall ms | CPU ms | RTF | process peak so far MiB |",
    );
    table(
        &mut s,
        "First transcription (the load is included)",
        "Load time is `load_ms`, model initialisation only. The process adapter loads on every call, so all its calls are First transcriptions.",
        "first",
        &|g| vec![g.model.clone(), g.fixture.clone(), format!("{}", g.threads), g.adapter.clone(), g.n.to_string(), ms(&Some(g.wall_ms.clone())), ms(&g.cpu_ms), ms(&g.load_ms), mb(g.peak_rss_kb), if g.baseline_not_comparable { "not comparable".into() } else { g.vs_whisper_cli_ms.map_or("-".into(), |d| format!("{d:+.0}")) }],
        "| model | fixture | threads | adapter | n | wall ms | CPU ms | load ms | process peak so far MiB | wall vs whisper-cli ms |",
    );
    {
        let mut peaks: std::collections::BTreeMap<(String, String), u64> =
            std::collections::BTreeMap::new();
        for g in groups.iter().filter(|g| g.workers.is_none()) {
            if let Some(k) = g.peak_rss_kb {
                let e = peaks
                    .entry((g.model.clone(), g.adapter.clone()))
                    .or_insert(0);
                *e = (*e).max(k);
            }
        }
        if !peaks.is_empty() {
            writeln!(s, "## Peak RSS per model and adapter\n\nThe largest resident set the process holding the model reached over all its jobs (the longest fixture, the most threads): the host's under `library` and `ffi`, the child's under `process` and `whisper-cli`.\n\n| model | adapter | peak RSS MiB |\n|---|---|---|").unwrap();
            for ((m, a), k) in peaks {
                writeln!(s, "| {m} | {a} | {} |", mb(Some(k))).unwrap();
            }
            writeln!(s).unwrap();
        }
    }
    let overhead: Vec<&Group> = groups
        .iter()
        .filter(|g| g.package_overhead_ms.is_some() && g.workers.is_none())
        .collect();
    if !overhead.is_empty() {
        writeln!(s, "## Package overhead\n\nHost wall time − `core_ms` (`core_ms` is whole milliseconds, so a figure of 1 ms or less is at the resolution of the measurement). Under the process adapter it includes process start-up, a real cost of that adapter. The last column is `core_ms − (load + decode + inference)`: JSON parsing, the annotation filter and waiting for the lock, reported on its own.\n").unwrap();
        writeln!(s, "| model | fixture | threads | adapter | mode | n | Package overhead ms | core ms not in load/decode/inference |\n|---|---|---|---|---|---|---|---|").unwrap();
        for g in overhead {
            writeln!(
                s,
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                g.model,
                g.fixture,
                g.threads,
                g.adapter,
                g.mode,
                g.n,
                ms(&g.package_overhead_ms),
                ms(&g.core_residual_ms)
            )
            .unwrap();
        }
        writeln!(s).unwrap();
    }
    let queue: Vec<&Group> = groups.iter().filter(|g| g.workers.is_some()).collect();
    if !queue.is_empty() {
        writeln!(s, "## Queue throughput\n\nW concurrent workers × T threads, each on a Loaded model. Audio hours transcribed per wall-clock hour over the window in which the workers ran together. Each repeat is an independent window: all workers start afresh and run together.\n").unwrap();
        writeln!(s, "| model | fixture | workers × threads | adapter | windows | audio h per h, median (min–max) |\n|---|---|---|---|---|---|").unwrap();
        for g in queue {
            writeln!(
                s,
                "| {} | {} | {}×{} | {} | {} | {} |",
                g.model,
                g.fixture,
                g.workers.unwrap(),
                g.threads,
                g.adapter,
                g.windows,
                g.audio_hours_per_hour
                    .as_ref()
                    .map_or("-".into(), |v| format!(
                        "{:.1} ({:.1}–{:.1})",
                        v.median, v.min, v.max
                    ))
            )
            .unwrap();
        }
    }
    s
}
