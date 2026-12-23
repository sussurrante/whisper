use crate::record::Record;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    pub median: f64,
    pub min: f64,
    pub max: f64,
}

impl Stat {
    fn of(mut v: Vec<f64>) -> Option<Stat> {
        if v.is_empty() {
            return None;
        }
        v.sort_by(|a, b| a.partial_cmp(b).expect("finite timings"));
        let n = v.len();
        let median = if n % 2 == 1 {
            v[n / 2]
        } else {
            (v[n / 2 - 1] + v[n / 2]) / 2.0
        };
        Some(Stat {
            median,
            min: v[0],
            max: v[n - 1],
        })
    }
}

/// The records of one (adapter, mode, model, fixture, threads, workers) cell.
#[derive(Debug, Clone)]
pub struct Group {
    pub package: String,
    pub adapter: String,
    pub mode: String,
    pub model: String,
    pub fixture: String,
    /// Threads asked for.
    pub threads: u32,
    /// Threads the engine really used, from Diagnostics.
    pub effective_threads: Option<u32>,
    pub workers: Option<u32>,
    pub n: usize,
    pub duration_ms: u64,
    pub wall_ms: Stat,
    pub cpu_ms: Option<Stat>,
    pub core_ms: Option<Stat>,
    pub load_ms: Option<Stat>,
    pub decode_ms: Option<Stat>,
    pub inference_ms: Option<Stat>,
    /// `core_ms - (load + decode + inference)`: JSON parsing, the annotation filter, waiting for
    /// the lock. Its own line, never folded into Package overhead.
    pub core_residual_ms: Option<Stat>,
    /// Host wall time minus `core_ms`. Under the process adapter it includes process start-up.
    pub package_overhead_ms: Option<Stat>,
    /// Peak RSS of the process that held the model, the largest over the group, in KiB.
    pub peak_rss_kb: Option<u64>,
    pub rss_before_load_kb: Option<u64>,
    /// Median host wall time over the audio's duration, on a Loaded model only.
    pub rtf: Option<f64>,
    /// Median host wall time minus the `whisper-cli` baseline's, for the same model, fixture,
    /// threads and mode.
    pub vs_whisper_cli_ms: Option<f64>,
    /// The fixture is encoded (derived): the baseline decodes it with its own decoder, so its
    /// time is not a like-for-like comparison and `vs_whisper_cli_ms` is left empty.
    pub baseline_not_comparable: bool,
    /// Queue groups: audio hours transcribed per wall-clock hour over the concurrent window.
    pub audio_hours_per_hour: Option<Stat>,
    /// Queue groups: independent windows (the repeats of a queue shape); `n` counts records.
    pub windows: usize,
}

type Key = (String, String, String, String, u32, Option<u32>);

fn key(r: &Record) -> Key {
    (
        r.adapter.clone(),
        r.mode.clone(),
        r.model.clone(),
        r.fixture.clone(),
        r.threads,
        r.queue.as_ref().map(|q| q.workers),
    )
}

/// The PHP SDK loads the model itself before it calls the core, so under `ffi` the core sees a
/// loaded model: `core_ms` excludes the load, and `load_ms` is the SDK's own measurement of work
/// the core did for it. That load is not Package overhead. Under `library` and `process` the load
/// happens inside the core's call and is in `core_ms`.
fn load_outside_core_ms(r: &Record) -> f64 {
    match (&r.diag, r.adapter.as_str()) {
        (Some(d), "ffi") => d.load_ms.unwrap_or(0) as f64,
        _ => 0.0,
    }
}

pub fn summarise(records: &[Record]) -> Vec<Group> {
    let mut cells: BTreeMap<Key, Vec<&Record>> = BTreeMap::new();
    for r in records {
        cells.entry(key(r)).or_default().push(r);
    }
    let mut groups: Vec<Group> = cells
        .iter()
        .map(|(k, rs)| {
            let stat = |f: &dyn Fn(&Record) -> Option<f64>| {
                Stat::of(rs.iter().filter_map(|r| f(r)).collect())
            };
            let first = rs[0];
            let rtf = (first.mode == "loaded")
                .then(|| stat(&|r| Some(r.wall_ms / r.duration_ms as f64)))
                .flatten()
                .map(|s| s.median);
            // One figure per independent window: audio over the window in which the workers
            // ran together. The repeats of a queue shape are its windows, not its records.
            let mut by_run: BTreeMap<u32, Vec<&Record>> = BTreeMap::new();
            if k.5.is_some() {
                for r in rs.iter() {
                    by_run
                        .entry(r.queue.as_ref().map_or(0, |q| q.run))
                        .or_default()
                        .push(r);
                }
            }
            let window_figures: Vec<f64> = by_run
                .values()
                .filter_map(|w| {
                    let start = w.iter().filter_map(|r| r.start_unix_ms).min()?;
                    let end = w.iter().filter_map(|r| r.end_unix_ms).max()?;
                    let audio: u64 = w.iter().map(|r| r.duration_ms).sum();
                    (end > start).then(|| audio as f64 / (end - start) as f64)
                })
                .collect();
            let audio_hours_per_hour = Stat::of(window_figures);
            let windows = by_run.len();
            Group {
                package: first.package.clone(),
                adapter: k.0.clone(),
                mode: k.1.clone(),
                model: k.2.clone(),
                fixture: k.3.clone(),
                threads: k.4,
                effective_threads: first.diag.as_ref().map(|d| d.threads),
                workers: k.5,
                n: rs.len(),
                duration_ms: first.duration_ms,
                wall_ms: stat(&|r| Some(r.wall_ms)).expect("a group has records"),
                cpu_ms: stat(&|r| r.cpu_ms),
                core_ms: stat(&|r| r.diag.as_ref().map(|d| d.core_ms as f64)),
                load_ms: stat(&|r| r.diag.as_ref().and_then(|d| d.load_ms).map(|v| v as f64)),
                decode_ms: stat(&|r| r.diag.as_ref().map(|d| d.decode_ms as f64)),
                inference_ms: stat(&|r| r.diag.as_ref().map(|d| d.inference_ms as f64)),
                core_residual_ms: stat(&|r| {
                    r.diag.as_ref().map(|d| {
                        let load_in_core = d.load_ms.unwrap_or(0) as f64 - load_outside_core_ms(r);
                        d.core_ms as f64 - (load_in_core + (d.decode_ms + d.inference_ms) as f64)
                    })
                }),
                package_overhead_ms: stat(&|r| {
                    r.diag
                        .as_ref()
                        .map(|d| r.wall_ms - d.core_ms as f64 - load_outside_core_ms(r))
                }),
                peak_rss_kb: rs.iter().filter_map(|r| r.peak_rss_kb).max(),
                rss_before_load_kb: rs.iter().filter_map(|r| r.rss_before_load_kb).min(),
                rtf,
                vs_whisper_cli_ms: None,
                baseline_not_comparable: false,
                audio_hours_per_hour,
                windows,
            }
        })
        .collect();
    // The comparison with the baseline: same mode, model, fixture, threads, no queue.
    let baselines: Vec<(String, String, String, u32, f64)> = groups
        .iter()
        .filter(|g| g.adapter == "whisper-cli" && g.workers.is_none())
        .map(|g| {
            (
                g.mode.clone(),
                g.model.clone(),
                g.fixture.clone(),
                g.threads,
                g.wall_ms.median,
            )
        })
        .collect();
    let encoded = encoded_fixtures(records);
    for g in groups
        .iter_mut()
        .filter(|g| g.adapter != "whisper-cli" && g.workers.is_none())
    {
        if encoded.contains(&g.fixture) {
            g.baseline_not_comparable = true;
            continue;
        }
        if let Some(b) = baselines
            .iter()
            .find(|b| b.0 == g.mode && b.1 == g.model && b.2 == g.fixture && b.3 == g.threads)
        {
            g.vs_whisper_cli_ms = Some(g.wall_ms.median - b.4);
        }
    }
    groups
}

/// Lower-case letters and digits only: the comparison ignores case, spacing and punctuation.
fn normalised(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Fixtures the run says are encoded: provenance `derived` (the plan's `from` entries, such as
/// the MP3). The baseline decodes those itself and receives 16-bit samples that differ from the
/// core's by rounding (verified on `en_long_3m_mp3`: 1 LSB on 2,765 of 2.88M samples), which can
/// change the decoding. The decoder is not at fault; the inputs are equivalent, not identical.
fn encoded_fixtures(records: &[Record]) -> BTreeSet<String> {
    records
        .iter()
        .flat_map(|r| r.host.fixtures.iter())
        .filter(|(_, f)| f["provenance"] == "derived")
        .map(|(n, _)| n.clone())
        .collect()
}

fn is_core(adapter: &str) -> bool {
    adapter != "whisper-cli"
}

type Cells = BTreeMap<(String, String, u32), BTreeMap<String, BTreeSet<String>>>;

fn text_cells(records: &[Record]) -> Cells {
    let mut cells = Cells::new();
    for r in records.iter().filter(|r| r.queue.is_none()) {
        if let Some(t) = &r.text {
            cells
                .entry((r.model.clone(), r.fixture.clone(), r.threads))
                .or_default()
                .entry(r.adapter.clone())
                .or_default()
                .insert(normalised(t));
        }
    }
    cells
}

/// Cells (model, fixture, threads) whose texts must agree and do not (ADR 0010: the baseline
/// runs the same Decoding profile, so a difference means the comparison is not between like and
/// like). The core adapters (`library`, `ffi`, `process`) must agree among themselves on every
/// cell. `whisper-cli` must agree with them on every fixture that is not encoded; on an encoded
/// one its difference is measured by `baseline_text_differences` instead. Records without a text
/// are not compared.
pub fn text_disagreements(records: &[Record]) -> Vec<String> {
    let encoded = encoded_fixtures(records);
    let mut out = Vec::new();
    for ((model, fixture, threads), by_adapter) in text_cells(records) {
        let strict = !encoded.contains(&fixture);
        let all: BTreeSet<&String> = by_adapter
            .iter()
            .filter(|(a, _)| strict || is_core(a))
            .flat_map(|(_, t)| t)
            .collect();
        if all.len() > 1 {
            let adapters: Vec<&str> = by_adapter
                .keys()
                .map(String::as_str)
                .filter(|a| strict || is_core(a))
                .collect();
            out.push(format!(
                "{model} {fixture} threads={threads}: {} different texts across {}",
                all.len(),
                adapters.join(", ")
            ));
        }
    }
    out
}

/// How far the baseline's text is from the core's on one cell of an encoded fixture.
#[derive(Debug, Clone, PartialEq)]
pub struct BaselineDifference {
    pub model: String,
    pub fixture: String,
    pub threads: u32,
    /// Word-level edit distance (substitutions, insertions, deletions); the largest over the
    /// baseline's distinct texts in the cell.
    pub differing_words: usize,
    /// Words in the core's text.
    pub total_words: usize,
}

/// Word tokens: runs of letters and digits, lower-cased. Spacing and punctuation between words
/// (a dash with or without spaces, a full stop) never count.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn edit_distance(a: &[String], b: &[String]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            cur.push(
                (prev[j] + usize::from(x != y))
                    .min(prev[j + 1] + 1)
                    .min(cur[j] + 1),
            );
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The cells of encoded fixtures where the baseline's text differs from the core's (the core
/// adapters agree there, or `text_disagreements` already refuses). Words, not characters: the
/// text is split on whitespace, then case and punctuation are ignored as in the strict comparison.
pub fn baseline_text_differences(records: &[Record]) -> Vec<BaselineDifference> {
    let encoded = encoded_fixtures(records);
    // Raw texts keep their word boundaries; the normalised set only decides equality.
    let mut raw: BTreeMap<(String, String, u32, bool), BTreeSet<String>> = BTreeMap::new();
    for r in records.iter().filter(|r| r.queue.is_none()) {
        if let (Some(t), true) = (&r.text, encoded.contains(&r.fixture)) {
            raw.entry((
                r.model.clone(),
                r.fixture.clone(),
                r.threads,
                is_core(&r.adapter),
            ))
            .or_default()
            .insert(t.clone());
        }
    }
    let mut out = Vec::new();
    for ((model, fixture, threads, core), core_texts) in raw.clone() {
        if !core {
            continue;
        }
        let Some(base) = raw.get(&(model.clone(), fixture.clone(), threads, false)) else {
            continue;
        };
        let Some(c) = core_texts.iter().next().map(|t| words(t)) else {
            continue;
        };
        let worst = base
            .iter()
            .map(|b| edit_distance(&c, &words(b)))
            .max()
            .unwrap_or(0);
        {
            out.push(BaselineDifference {
                model,
                fixture,
                threads,
                differing_words: worst,
                total_words: c.len(),
            });
        }
    }
    out
}
