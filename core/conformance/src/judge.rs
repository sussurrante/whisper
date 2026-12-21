//! Judging driver output: one verdict per conformance case.
//!
//! A conformance driver never judges; this is the only place that does (ADR 0008). Within
//! one target and Native core version a golden is compared `exact`. A tolerance class is
//! accepted only on a `like` case that requires the external decoder, which is where bytes
//! legitimately move.
use crate::exact;
use crate::schemas;
use crate::strict;
use crate::tolerance::{self, Class};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

pub const GROUPS: [&str; 6] = [
    "engine",
    "decoding",
    "output",
    "errors",
    "models",
    "core-install",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Pass,
    Fail(String),
    /// The driver reported an unmet environment tag.
    SkippedEnvironment(String),
    /// The driver reported an optional surface the package doesn't declare.
    NotApplicable(String),
}

#[derive(Debug, Clone)]
pub struct Case {
    pub id: String,
    pub group: String,
    pub op: String,
    pub requires: Vec<String>,
    pub expect: Option<Value>,
    pub has_cache_after: bool,
    /// The case file as parsed.
    pub raw: Value,
}

impl Case {
    fn requires(&self, tag: &str) -> bool {
        self.requires.iter().any(|r| r == tag)
    }
}

/// Read every `<dir>/<group>/<id>.json`, sorted by id. The id must match the file name.
pub fn load_cases(dir: &Path) -> Result<Vec<Case>, String> {
    let mut cases: Vec<Case> = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let group = entry.file_name().to_string_lossy().into_owned();
        if !GROUPS.contains(&group.as_str()) {
            return Err(format!("{}: '{group}' is not a case group", path.display()));
        }
        for file in fs::read_dir(&path).map_err(|e| e.to_string())?.flatten() {
            let fp = file.path();
            if fp.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&fp).map_err(|e| format!("{}: {e}", fp.display()))?;
            let v: Value = serde_json::from_str(&text)
                .map_err(|e| format!("{}: invalid JSON: {e}", fp.display()))?;
            let stem = fp.file_stem().unwrap().to_string_lossy().into_owned();
            let id = v["id"].as_str().unwrap_or_default();
            if id != stem {
                return Err(format!(
                    "{}: id '{id}' must equal the file name",
                    fp.display()
                ));
            }
            if cases.iter().any(|c| c.id == id) {
                return Err(format!("duplicate case id '{id}'"));
            }
            cases.push(Case {
                id: id.to_string(),
                group: group.clone(),
                op: v["op"].as_str().unwrap_or("transcribe").to_string(),
                requires: v["requires"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                expect: v.get("expect").cloned(),
                has_cache_after: v.get("cache_after").is_some(),
                raw: v.clone(),
            });
        }
    }
    cases.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(cases)
}

pub struct Report {
    /// One per case, by id, then one per line naming a case that doesn't exist.
    pub outcomes: Vec<(String, Outcome)>,
}

impl Report {
    pub fn failures(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|(_, o)| matches!(o, Outcome::Fail(_)))
            .count()
    }

    pub fn summary(&self) -> String {
        let n = |f: fn(&Outcome) -> bool| self.outcomes.iter().filter(|(_, o)| f(o)).count();
        format!(
            "{} passed, {} failed, {} skipped (environment), {} not applicable",
            n(|o| *o == Outcome::Pass),
            self.failures(),
            n(|o| matches!(o, Outcome::SkippedEnvironment(_))),
            n(|o| matches!(o, Outcome::NotApplicable(_))),
        )
    }

    pub fn render(&self) -> String {
        let mut s = String::new();
        for (id, o) in &self.outcomes {
            let (tag, why) = match o {
                Outcome::Pass => ("pass", String::new()),
                Outcome::Fail(w) => ("FAIL", format!(": {w}")),
                Outcome::SkippedEnvironment(w) => ("skip", format!(" (environment: {w})")),
                Outcome::NotApplicable(w) => ("n/a ", format!(" ({w})")),
            };
            s.push_str(&format!("{tag}  {id}{why}\n"));
        }
        s.push_str(&self.summary());
        s.push('\n');
        s
    }
}

enum Line {
    Envelope(Value),
    Skip(Outcome),
    Bad(String),
}

fn parse_line(v: Value, package: &str, case: Option<&Case>) -> (String, Line) {
    let Some(obj) = v.as_object() else {
        return ("?".into(), Line::Bad("not an object".into()));
    };
    let id = obj
        .get("case")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string();
    let bad = |m: String| (id.clone(), Line::Bad(m));
    if let Err(e) = schemas::check_driver_line(&v) {
        return bad(format!("not a valid driver output line: {e}"));
    }
    let has = |k: &str| obj.contains_key(k);
    let (second, allowed): (&str, &[&str]) = if has("envelope") {
        ("envelope", &["case", "package", "adapter", "envelope"])
    } else {
        (
            "skipped",
            &["case", "package", "adapter", "skipped", "reason"],
        )
    };
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return bad(format!("unexpected key '{k}'"));
    }
    if !has(second) || (second == "skipped" && !has("reason")) {
        return bad("neither an envelope nor a complete skip".into());
    }
    if obj.get("package").and_then(Value::as_str) != Some(package) {
        return bad(format!("package is not '{package}'"));
    }
    if !matches!(
        obj.get("adapter").and_then(Value::as_str),
        Some("ffi" | "process" | "library")
    ) {
        return bad("adapter must be ffi, process or library".into());
    }
    if second == "envelope" {
        return (id, Line::Envelope(obj["envelope"].clone()));
    }
    let reason = obj["reason"].as_str().unwrap_or("").to_string();
    if reason.is_empty() {
        return bad("empty skip reason".into());
    }
    let Some(case) = case else {
        return (id, Line::Bad("skip for an unknown case".into()));
    };
    let surface = case.requires.iter().any(|r| r.starts_with("surface:"));
    let env_tag = case.requires.iter().any(|r| !r.starts_with("surface:"));
    match obj["skipped"].as_str() {
        Some("environment") if env_tag => (id, Line::Skip(Outcome::SkippedEnvironment(reason))),
        Some("environment") => {
            bad("environment skip, but the case requires no environment tag".into())
        }
        Some("not_applicable") if package == "core" => {
            bad("the core reference driver exposes every optional surface".into())
        }
        Some("not_applicable") if surface => (id, Line::Skip(Outcome::NotApplicable(reason))),
        Some("not_applicable") => {
            bad("not_applicable, but the case requires no optional surface".into())
        }
        _ => bad("skipped must be environment or not_applicable".into()),
    }
}

/// What a model-management case is judged on besides the envelope: the cache the driver left
/// (`cache_after`), the requests the fake mirror logged (`requests`). Only the tooling that ran
/// the driver and the mirror has it; the driver never reports it.
pub struct Evidence {
    /// The registry the model cache was prepared from, for `{sha256}` in `cache_after`.
    pub registry: std::path::PathBuf,
    /// One cache root per case: `<cache_roots>/<case id>`.
    pub cache_roots: std::path::PathBuf,
    /// The mirror's whole request log (entries carry their `case`).
    pub mirror_log: Vec<Value>,
    /// The Native core the package under test is pinned to, for core-install cases
    /// (`cache_before.core`, and `cache_after` values of `pinned`).
    pub core: Option<crate::mirror::cache::CoreRelease>,
}

/// Judge the driver's JSONL `lines` for `package` against `cases` and the goldens in
/// `goldens_dir` (`<case-id>.json`, each the Transcript). A case that asks for a cache layout or
/// request expectations without `Evidence` fails.
pub fn judge(cases: &[Case], goldens_dir: &Path, package: &str, lines: &str) -> Report {
    judge_with(cases, goldens_dir, package, lines, None)
}

/// [`judge`] with the evidence of a run against the fake mirror.
pub fn judge_with(
    cases: &[Case],
    goldens_dir: &Path,
    package: &str,
    lines: &str,
    evidence: Option<&Evidence>,
) -> Report {
    let by_id: BTreeMap<&str, &Case> = cases.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut parsed: BTreeMap<String, Vec<Line>> = BTreeMap::new();
    let mut unparseable: Vec<(usize, String)> = Vec::new();
    for (n, raw) in lines
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        // A lenient parse finds the case; the strict one then rejects duplicate keys.
        let lenient: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(e) => {
                unparseable.push((n + 1, format!("not JSON: {e}")));
                continue;
            }
        };
        let id_guess = lenient["case"].as_str().map(String::from);
        let case = id_guess.as_deref().and_then(|i| by_id.get(i).copied());
        let (id, line) = match strict::parse(raw) {
            Ok(v) => parse_line(v, package, case),
            Err(e) => (id_guess.unwrap_or_else(|| "?".into()), Line::Bad(e)),
        };
        parsed.entry(id).or_default().push(line);
    }
    let missing = match unparseable.first() {
        Some((n, e)) => format!("no driver output line (line {n} of the output: {e})"),
        None => "no driver output line".to_string(),
    };
    let mut outcomes = Vec::new();
    for case in cases {
        let o = match parsed.get(&case.id).map(Vec::as_slice) {
            None | Some([]) => Outcome::Fail(missing.clone()),
            Some([_, _, ..]) => Outcome::Fail("more than one driver output line".into()),
            Some([Line::Bad(m)]) => Outcome::Fail(m.clone()),
            Some([Line::Skip(o)]) => o.clone(),
            Some([Line::Envelope(env)]) => {
                match verdict(case, env, goldens_dir, &by_id, &parsed, evidence) {
                    Ok(()) => Outcome::Pass,
                    Err(m) => Outcome::Fail(m),
                }
            }
        };
        outcomes.push((case.id.clone(), o));
    }
    for (n, e) in &unparseable {
        outcomes.push((format!("line {n}"), Outcome::Fail(e.clone())));
    }
    let known: BTreeSet<&str> = by_id.keys().copied().collect();
    for id in parsed.keys().filter(|i| !known.contains(i.as_str())) {
        outcomes.push((id.clone(), Outcome::Fail("no such conformance case".into())));
    }
    Report { outcomes }
}

fn success_transcript(env: &Value) -> Result<&Value, String> {
    let o: &Map<String, Value> = env.as_object().ok_or("envelope is not an object")?;
    if o.get("ok") != Some(&Value::Bool(true)) {
        let code = env["error"]["code"].as_str().unwrap_or("?");
        return Err(format!("expected a success envelope, got failure '{code}'"));
    }
    let keys: Vec<&str> = o.keys().map(String::as_str).collect();
    if keys != ["ok", "result", "diag"] {
        return Err(format!(
            "envelope keys {keys:?}, expected [ok, result, diag]"
        ));
    }
    let t = &env["result"];
    if !t.is_object() {
        return Err("result is not a Transcript".into());
    }
    tolerance::invariants(t)?;
    Ok(t)
}

fn verdict(
    case: &Case,
    env: &Value,
    goldens_dir: &Path,
    by_id: &BTreeMap<&str, &Case>,
    parsed: &BTreeMap<String, Vec<Line>>,
    evidence: Option<&Evidence>,
) -> Result<(), String> {
    if case.op != "transcribe" {
        // An operation: the envelope's outcome (when the case has one), then the evidence.
        if case.expect.is_some() {
            outcome(case, env, goldens_dir, by_id, parsed)?;
        }
        return operation_evidence(case, env, evidence);
    }
    outcome(case, env, goldens_dir, by_id, parsed)?;
    // A transcribe case may also assert the requests it made or the cache it left (a load of an
    // uninstalled or tampered core must not fetch anything).
    if case.raw.get("requests").is_some() || case.raw.get("cache_after").is_some() {
        operation_evidence(case, env, evidence)?;
    }
    Ok(())
}

/// `cache_after`, `requests` and a list's `includes` of an operation case.
fn operation_evidence(case: &Case, env: &Value, evidence: Option<&Evidence>) -> Result<(), String> {
    let raw = &case.raw;
    if let Some(includes) = raw["expect"].get("includes").and_then(Value::as_array) {
        let models = env["result"]["models"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for want in includes {
            if !models.contains(want) {
                return Err(format!("the list result has no entry {want}"));
            }
        }
    }
    let wants = raw.get("cache_after").is_some() || raw.get("requests").is_some();
    let Some(ev) = evidence else {
        return if wants {
            Err("the case asserts a cache layout or requests, but the judge was given no evidence (run it through `cargo xtask conformance <package>`)".into())
        } else {
            Ok(())
        };
    };
    if let Some(after) = raw.get("cache_after") {
        let model = raw["options"]["model"].as_str();
        let sha = match model {
            Some(m) => crate::mirror::cache::sha256_of(&ev.registry, m)?,
            None => String::new(),
        };
        let problems = crate::mirror::cache::check_with(
            &ev.cache_roots.join(&case.id),
            after,
            &sha,
            ev.core.as_ref(),
        );
        if !problems.is_empty() {
            return Err(format!("cache_after: {}", problems.join("; ")));
        }
    }
    if let Some(expected) = raw.get("requests").and_then(Value::as_array) {
        let got: Vec<&Value> = ev
            .mirror_log
            .iter()
            .filter(|e| e["case"].as_str() == Some(case.id.as_str()))
            .collect();
        let show = |v: &Value| {
            format!(
                "{} {}",
                v["range"].as_str().unwrap_or("(no range)"),
                v["status"]
            )
        };
        if got.len() != expected.len() {
            return Err(format!(
                "requests: the mirror saw {} for this case ({}), expected {}",
                got.len(),
                got.iter().map(|v| show(v)).collect::<Vec<_>>().join(", "),
                expected.len()
            ));
        }
        for (n, (e, g)) in expected.iter().zip(&got).enumerate() {
            let range_ok = e["range"] == g["range"];
            let status_ok = e["status"] == g["status"];
            let auth_ok = e.get("auth").is_none_or(|a| a == &g["auth"]);
            if !(range_ok && status_ok && auth_ok) {
                return Err(format!(
                    "request {n}: the mirror saw {} (auth {}), expected {} (auth {})",
                    show(g),
                    g["auth"],
                    show(e),
                    e.get("auth").map(|a| a.to_string()).unwrap_or("any".into())
                ));
            }
        }
    }
    Ok(())
}

fn outcome(
    case: &Case,
    env: &Value,
    goldens_dir: &Path,
    by_id: &BTreeMap<&str, &Case>,
    parsed: &BTreeMap<String, Vec<Line>>,
) -> Result<(), String> {
    let expect = case.expect.as_ref();
    if let Some(code) = expect.and_then(|e| e.get("error")).and_then(Value::as_str) {
        return if env["ok"] == Value::Bool(false) {
            let got = env["error"]["code"].as_str().unwrap_or("?");
            if got == code {
                Ok(())
            } else {
                Err(format!("expected error '{code}', got '{got}'"))
            }
        } else {
            Err(format!("expected error '{code}', got a success envelope"))
        };
    }
    if expect.and_then(|e| e.get("ok")).is_some() {
        return if env["ok"] == Value::Bool(true) {
            Ok(())
        } else {
            Err(format!(
                "expected ok, got failure '{}'",
                env["error"]["code"].as_str().unwrap_or("?")
            ))
        };
    }
    if expect.and_then(|e| e.get("golden")).is_some() {
        let actual = success_transcript(env)?;
        let path = goldens_dir.join(format!("{}.json", case.id));
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("no golden at {}: {e}", path.display()))?;
        let golden: Value = serde_json::from_str(&text)
            .map_err(|e| format!("golden {} is not JSON: {e}", path.display()))?;
        return exact::equal(&golden, actual);
    }
    if let Some(like) = expect.and_then(|e| e.get("like")).and_then(Value::as_str) {
        let class_name = expect.and_then(|e| e["class"].as_str()).unwrap_or("");
        let class = Class::parse(class_name)?;
        if class != Class::Exact && !case.requires("external_decoder") {
            return Err(format!(
                "class '{class_name}' is allowed only for external-decoder inputs (ADR 0008); this case requires no external decoder"
            ));
        }
        let actual = success_transcript(env)?;
        let sibling = by_id
            .get(like)
            .ok_or_else(|| format!("like target '{like}' does not exist"))?;
        let Some([Line::Envelope(other)]) = parsed.get(&sibling.id).map(Vec::as_slice) else {
            return Err(format!(
                "like target '{like}' has no envelope from this driver"
            ));
        };
        let expected =
            success_transcript(other).map_err(|e| format!("like target '{like}': {e}"))?;
        return tolerance::like(expected, actual, &class);
    }
    Err("the expected outcome (a cache layout, for instance) is not judged yet".into())
}
