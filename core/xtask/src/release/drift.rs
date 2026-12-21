//! The drift report (ADR 0008): a new Native core version's Transcripts against the previous
//! one's, per target and case, judged by the tolerance classes (`conformance::tolerance`, the
//! implementation the comparator uses), for the maintainer to sign off. It reports; it never
//! decides: the maintainer's `Signed off:` line does (checked by `check-patch`).
use super::goldens::{parse_version, read_manifest, Goldens};
use conformance::tolerance::{like, Class};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;

/// The classes tried, tightest first, after `exact`.
const LADDER: [&str; 6] = [
    "same-words",
    "wer:0.02",
    "wer:0.05",
    "wer:0.10",
    "wer:0.15",
    "wer:0.25",
];

enum Verdict {
    Class(String),
    Beyond(String),
}

fn judge(old: &Value, new: &Value) -> Verdict {
    if conformance::exact::equal(old, new).is_ok() {
        return Verdict::Class("exact".into());
    }
    let mut last = String::new();
    for c in LADDER {
        match like(old, new, &Class::parse(c).expect("ladder classes parse")) {
            Ok(()) => return Verdict::Class(c.into()),
            Err(e) => last = e,
        }
        // language, probability and duration don't improve with a looser text class.
        if last.starts_with("language")
            || last.starts_with("duration_ms")
            || last.contains("transcript")
        {
            break;
        }
    }
    Verdict::Beyond(last)
}

fn golden(dir: &Path, case: &str) -> Result<Value, String> {
    let p = dir.join(format!("{case}.json"));
    serde_json::from_str(&fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?)
        .map_err(|e| format!("{}: {e}", p.display()))
}

pub fn report(root: &Path, previous: &str, new: &str) -> Result<String, String> {
    let g = Goldens::load(root)?;
    let pv = parse_version(previous).filter(|v| g.versions.contains_key(v));
    let nv = parse_version(new).filter(|v| g.versions.contains_key(v));
    let (Some(pv), Some(nv)) = (pv, nv) else {
        return Err(format!(
            "both {previous} and {new} need goldens under {}",
            root.display()
        ));
    };
    let mut rows = String::new();
    let (mut total, mut moved) = (0, 0);
    let mut engines = String::new();
    for t in g.targets(nv) {
        if !g.targets(pv).contains(t) {
            let _ = writeln!(rows, "| {t} | (all) | added target: no previous goldens |");
            continue;
        }
        let (od, nd) = (g.dir(pv, t), g.dir(nv, t));
        let (mo, mn) = (read_manifest(&od)?, read_manifest(&nd)?);
        let _ = writeln!(
            engines,
            "- {t}: engine {} to {}",
            mo["engine_commit"].as_str().unwrap_or("?"),
            mn["engine_commit"].as_str().unwrap_or("?")
        );
        let cases: BTreeSet<&String> = mo["goldens"]
            .as_object()
            .into_iter()
            .flatten()
            .chain(mn["goldens"].as_object().into_iter().flatten())
            .map(|(k, _)| k)
            .collect();
        for case in cases {
            total += 1;
            let (in_old, in_new) = (
                mo["goldens"].get(case).is_some(),
                mn["goldens"].get(case).is_some(),
            );
            let verdict = match (in_old, in_new) {
                (true, false) => {
                    moved += 1;
                    "removed (in the previous core only)".to_string()
                }
                (false, true) => {
                    moved += 1;
                    "added (no previous golden)".to_string()
                }
                _ => match judge(&golden(&od, case)?, &golden(&nd, case)?) {
                    Verdict::Class(c) => {
                        if c != "exact" {
                            moved += 1;
                        }
                        c
                    }
                    Verdict::Beyond(why) => {
                        moved += 1;
                        format!("beyond every class: {why}")
                    }
                },
            };
            // The target and case sit between their own bars so a row can be found by both.
            let _ = writeln!(rows, "| {t} | {case} | {verdict} |");
        }
    }
    let mut r = format!("# Drift report: core {previous} to {new}\n\n");
    r.push_str("Each Transcript of the new Native core against the previous one's, by the tightest tolerance class under which they are alike (`exact`, `same-words`, `wer:<x>`; ADR 0008). The report states the drift; the maintainer decides whether it is acceptable for a core minor.\n\n");
    r.push_str(&engines);
    r.push('\n');
    if moved == 0 {
        let _ = writeln!(r, "No Transcript changed: all {total} goldens are exact.\n");
    } else {
        let _ = writeln!(r, "{moved} of {total} goldens changed.\n");
    }
    r.push_str("| Target | Case | Tightest class |\n|---|---|---|\n");
    r.push_str(&rows);
    r.push_str("\nSigned off: (pending)\n");
    Ok(r)
}
