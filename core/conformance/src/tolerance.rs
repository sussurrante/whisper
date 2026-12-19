//! Tolerance classes (#12 Q12): `exact`, `same-words` and `wer:<x>`.
//!
//! Where they may be used is decided by the caller (see `judge`): within one target and Native
//! core version comparison is exact; the other classes are for external-decoder inputs, drift
//! reports and a new target's sanity diff (ADR 0008).
use crate::exact;
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq)]
pub enum Class {
    Exact,
    SameWords,
    /// Word error rate bound; character error rate for `zh`, `ja`, `ko`.
    Wer(f64),
}

impl Class {
    pub fn parse(s: &str) -> Result<Class, String> {
        match s {
            "exact" => Ok(Class::Exact),
            "same-words" => Ok(Class::SameWords),
            _ => s
                .strip_prefix("wer:")
                .filter(|x| is_decimal(x))
                .and_then(|x| x.parse::<f64>().ok())
                .map(Class::Wer)
                .ok_or_else(|| format!("unknown tolerance class '{s}'")),
        }
    }
}

/// The case schema's pattern for the number in `wer:<x>`: `[0-9]+(\.[0-9]+)?`.
fn is_decimal(x: &str) -> bool {
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    match x.split_once('.') {
        Some((a, b)) => digits(a) && digits(b),
        None => digits(x),
    }
}

/// Is `actual` like `expected` under `class`? Both are Transcripts.
pub fn like(expected: &Value, actual: &Value, class: &Class) -> Result<(), String> {
    if *class == Class::Exact {
        return exact::equal(expected, actual);
    }
    invariants(expected).map_err(|e| format!("expected transcript: {e}"))?;
    invariants(actual).map_err(|e| format!("actual transcript: {e}"))?;
    if expected["language"] != actual["language"] {
        return Err(format!(
            "language: expected {}, got {}",
            expected["language"], actual["language"]
        ));
    }
    match (
        expected["language_probability"].as_f64(),
        actual["language_probability"].as_f64(),
    ) {
        (None, None) => {}
        (Some(x), Some(y)) if (x - y).abs() <= 0.02 + 1e-9 => {}
        (x, y) => {
            return Err(format!(
                "language_probability: expected {x:?}, got {y:?} (±0.02)"
            ))
        }
    }
    let (dx, dy) = (
        expected["duration_ms"].as_f64().unwrap_or(f64::NAN),
        actual["duration_ms"].as_f64().unwrap_or(f64::NAN),
    );
    if (dx - dy).abs().is_nan() || (dx - dy).abs() > 100.0 {
        return Err(format!("duration_ms: expected {dx}, got {dy} (±100)"));
    }
    let (te, ta) = (
        expected["text"].as_str().unwrap_or(""),
        actual["text"].as_str().unwrap_or(""),
    );
    match class {
        Class::SameWords => {
            let (ne, na) = (squash(te), squash(ta));
            if ne == na {
                Ok(())
            } else {
                Err(format!(
                    "text differs after normalisation: {ne:?} vs {na:?}"
                ))
            }
        }
        Class::Wer(bound) => {
            let cjk = matches!(expected["language"].as_str(), Some("zh" | "ja" | "ko"));
            let (a, b): (Vec<String>, Vec<String>) = if cjk {
                (
                    squash(te).chars().map(String::from).collect(),
                    squash(ta).chars().map(String::from).collect(),
                )
            } else {
                (words(te), words(ta))
            };
            let rate = if a.is_empty() {
                if b.is_empty() {
                    0.0
                } else {
                    1.0
                }
            } else {
                edit_distance(&a, &b) as f64 / a.len() as f64
            };
            if rate <= *bound {
                Ok(())
            } else {
                Err(format!(
                    "{} {rate:.4} exceeds {bound}",
                    if cjk { "CER" } else { "WER" }
                ))
            }
        }
        Class::Exact => unreachable!(),
    }
}

fn punctuation() -> &'static Regex {
    static P: OnceLock<Regex> = OnceLock::new();
    P.get_or_init(|| Regex::new(r"\p{P}").unwrap())
}

/// NFKC, Unicode case-fold, every `P*` character removed; whitespace kept.
fn normalise(s: &str) -> String {
    let folded = caseless::default_case_fold_str(&s.nfkc().collect::<String>());
    punctuation().replace_all(&folded, "").into_owned()
}

/// The same, with all whitespace removed too.
fn squash(s: &str) -> String {
    normalise(s)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn words(s: &str) -> Vec<String> {
    normalise(s).split_whitespace().map(String::from).collect()
}

fn edit_distance(a: &[String], b: &[String]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(x != y);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The invariants every successful Transcript keeps (wire-format.md): `0 <= start_ms <=
/// end_ms <= duration_ms`, and segments ordered by `start_ms`.
pub fn invariants(t: &Value) -> Result<(), String> {
    let duration = t["duration_ms"]
        .as_u64()
        .ok_or("duration_ms is not an integer")?;
    let segments = t["segments"].as_array().ok_or("segments is not an array")?;
    let mut last = 0;
    for (i, s) in segments.iter().enumerate() {
        let (Some(start), Some(end)) = (s["start_ms"].as_u64(), s["end_ms"].as_u64()) else {
            return Err(format!("segment {i}: start_ms and end_ms must be integers"));
        };
        if !(start <= end && end <= duration) {
            return Err(format!(
                "segment {i}: need start_ms <= end_ms <= duration_ms, got {start}, {end}, {duration}"
            ));
        }
        if start < last {
            return Err(format!("segment {i}: segments are not ordered by start_ms"));
        }
        last = start;
    }
    Ok(())
}
