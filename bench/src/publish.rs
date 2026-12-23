use crate::record::Record;
use crate::summary::{summarise, text_disagreements};
use std::collections::BTreeSet;

/// Published figures are the median of at least this many repeats (#22 Q5).
pub const MIN_REPEATS: usize = 5;
/// The one-minute load average, read before the run, above which the machine is not idle.
/// The method says "otherwise idle" without a number; this one is a decision of #48.
pub const IDLE_LOAD1_MAX: f64 = 0.5;

/// Why a set of records may not be published as figures; empty when it may. This only checks
/// what the records can prove. That the hardware really was named and quiet is the maintainer's
/// word, recorded as `host.machine` and `host.load1_before`.
pub fn publishable(records: &[Record]) -> Vec<String> {
    let mut p = Vec::new();
    if records.is_empty() {
        return vec!["no records".into()];
    }
    if records
        .iter()
        .any(|r| r.host.machine.as_deref().is_none_or(str::is_empty))
    {
        p.push("not run on named hardware (give the machine a name)".into());
    }
    if records.iter().any(|r| r.host.indicative) {
        p.push("the run is marked indicative".into());
    }
    if records.iter().any(|r| r.host.ci) {
        p.push("a CI run is never published".into());
    }
    if records
        .iter()
        .any(|r| r.host.load1_before.is_none_or(|l| l > IDLE_LOAD1_MAX))
    {
        p.push(format!(
            "the machine was not idle: one-minute load average before the run missing or above {IDLE_LOAD1_MAX}"
        ));
    }
    for g in summarise(records) {
        if g.workers.is_some() && g.windows < MIN_REPEATS {
            p.push(format!(
                "queue {} {} {}x{}: {} independent windows, a published figure needs at least {MIN_REPEATS} repeats",
                g.model, g.fixture, g.workers.unwrap_or(0), g.threads, g.windows
            ));
        } else if g.workers.is_none() && g.n < MIN_REPEATS {
            p.push(format!(
                "{} {} {} {} threads={}: {} records, a published figure needs at least {MIN_REPEATS} repeats",
                g.adapter, g.mode, g.model, g.fixture, g.threads, g.n
            ));
        }
    }
    let one = |what: &str, vals: BTreeSet<String>, p: &mut Vec<String>| {
        if vals.len() > 1 {
            p.push(format!("records disagree on the {what}: {vals:?}"));
        }
    };
    one(
        "engine commit",
        records
            .iter()
            .map(|r| r.host.engine_commit.clone())
            .chain(
                records
                    .iter()
                    .filter_map(|r| r.diag.as_ref().map(|d| d.engine_commit.clone())),
            )
            .collect(),
        &mut p,
    );
    one(
        "core version",
        records
            .iter()
            .map(|r| r.host.core_version.clone())
            .chain(
                records
                    .iter()
                    .filter_map(|r| r.diag.as_ref().map(|d| d.core_version.clone())),
            )
            .collect(),
        &mut p,
    );
    one(
        "target",
        records
            .iter()
            .map(|r| r.host.target.clone())
            .chain(
                records
                    .iter()
                    .filter_map(|r| r.diag.as_ref().map(|d| d.target.clone())),
            )
            .collect(),
        &mut p,
    );
    one(
        "machine",
        records
            .iter()
            .map(|r| format!("{:?} / {}", r.host.machine, r.host.cpu_model))
            .collect(),
        &mut p,
    );
    for r in records.iter().take(1) {
        for (name, f) in &r.host.fixtures {
            let provenance = f["provenance"].as_str().unwrap_or_default();
            if provenance.starts_with("synthetic") {
                p.push(format!(
                    "fixture {name} is {provenance}: a published run uses real audio"
                ));
            } else if provenance == "derived"
                && f["file"]
                    .as_str()
                    .is_some_and(|file| file.to_lowercase().ends_with(".wav"))
            {
                p.push(format!(
                    "fixture {name} is marked derived (encoded) but its file is a .wav: the baseline's text is only excused for an encoded fixture"
                ));
            } else if provenance == "pinned" {
                p.extend(pinned_problems(name, f));
            } else if provenance != "fetched" && provenance != "derived" {
                p.push(format!(
                    "fixture {name} has unknown provenance '{provenance}': a published fixture is fetched, pinned or derived"
                ));
            }
        }
    }
    for d in text_disagreements(records) {
        p.push(format!(
            "text disagreement, the comparison is not like for like: {d}"
        ));
    }
    if !records.iter().any(|r| r.adapter == "whisper-cli") {
        p.push("no whisper-cli baseline records (the only comparison the method allows)".into());
    }
    p
}

/// A pinned fixture is real audio with a named origin: the report must be able to say where it
/// came from, under what licence, and which bytes (the source's SHA-256) it was cut from.
fn pinned_problems(name: &str, f: &serde_json::Value) -> Vec<String> {
    let mut p = Vec::new();
    let text = |k: &str| f[k].as_str().unwrap_or_default();
    for k in ["source_url", "source_sha256", "licence"] {
        if text(k).is_empty() {
            p.push(format!(
                "fixture {name} is pinned but its record has no {k}: a published fixture names its source and licence"
            ));
        }
    }
    if !text("source_url").is_empty() && !text("source_url").starts_with("https://") {
        p.push(format!("fixture {name}: the source URL is not https"));
    }
    let sha = text("source_sha256");
    if !sha.is_empty() && !(sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit())) {
        p.push(format!(
            "fixture {name}: source_sha256 is not a SHA-256 (64 hex digits)"
        ));
    }
    p
}
