//! `bench/plan.json`: what a published run measures (#22 Q10, Q11), and the pure parts of turning
//! it into jobs for the drivers.
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    /// A file `cargo xtask core fetch` puts in the fixtures cache.
    Fetched,
    /// A file the maintainer supplies in `<cache>/bench-fixtures/`.
    Supplied,
    /// Built from another fixture (the MP3 copy).
    Derived(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fixture {
    pub name: String,
    pub file: String,
    pub origin: Where,
    pub language: Option<String>,
    /// An indicative run may build a missing supplied fixture by repeating another one, for
    /// this many seconds. The result is labelled synthetic, and a published run refuses it.
    pub fallback: Option<(String, u32)>,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Queue {
    pub models: Vec<String>,
    pub fixture: String,
    pub workers: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub repeats: u32,
    pub models: Vec<String>,
    pub fixtures: Vec<Fixture>,
    /// `default` (min(4, cores)) and/or `all`.
    pub threads: Vec<String>,
    pub adapters: Vec<String>,
    pub queue: Queue,
}

pub const ADAPTERS: [&str; 4] = ["library", "ffi", "process", "whisper-cli"];

fn strings(v: &Value, what: &str) -> Result<Vec<String>, String> {
    v.as_array()
        .ok_or(format!("plan: {what} is not a list"))?
        .iter()
        .map(|s| {
            s.as_str()
                .map(String::from)
                .ok_or(format!("plan: {what} holds a non-string"))
        })
        .collect()
}

/// Parses the plan, checking every model against the registry's IDs.
pub fn parse(text: &str, registry_ids: &[String]) -> Result<Plan, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("plan: {e}"))?;
    let repeats = v["repeats"]
        .as_u64()
        .ok_or("plan: repeats is not a number")? as u32;
    let models = strings(&v["models"], "models")?;
    let fixtures = v["fixtures"]
        .as_array()
        .ok_or("plan: fixtures is not a list")?
        .iter()
        .map(|f| {
            let name = f["name"]
                .as_str()
                .ok_or("plan: a fixture without a name")?
                .to_string();
            let origin = match f["where"].as_str() {
                Some("fetched") => Where::Fetched,
                Some("supplied") => Where::Supplied,
                Some("derived") => Where::Derived(
                    f["from"]
                        .as_str()
                        .ok_or(format!("plan: derived fixture {name} has no `from`"))?
                        .to_string(),
                ),
                other => return Err(format!("plan: fixture {name}: unknown `where` {other:?}")),
            };
            Ok(Fixture {
                file: f["file"]
                    .as_str()
                    .ok_or(format!("plan: fixture {name} has no file"))?
                    .to_string(),
                language: f["language"].as_str().map(String::from),
                fallback: f["fallback"]["repeat_of"].as_str().map(|n| {
                    (
                        n.to_string(),
                        f["fallback"]["seconds"].as_u64().unwrap_or(0) as u32,
                    )
                }),
                note: f["note"].as_str().unwrap_or_default().to_string(),
                origin,
                name,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let threads = strings(&v["threads"], "threads")?;
    for t in &threads {
        if t != "default" && t != "all" {
            return Err(format!("plan: threads setting '{t}' is `default` or `all`"));
        }
    }
    let adapters = strings(&v["adapters"], "adapters")?;
    for a in &adapters {
        if !ADAPTERS.contains(&a.as_str()) {
            return Err(format!("plan: unknown adapter '{a}'"));
        }
    }
    let q = &v["queue"];
    let queue = Queue {
        models: strings(&q["models"], "queue.models")?,
        fixture: q["fixture"]
            .as_str()
            .ok_or("plan: queue.fixture")?
            .to_string(),
        workers: q["workers"]
            .as_array()
            .ok_or("plan: queue.workers")?
            .iter()
            .filter_map(|w| w.as_u64().map(|w| w as u32))
            .collect(),
    };
    for m in models.iter().chain(queue.models.iter()) {
        if !registry_ids.contains(m) {
            return Err(format!("plan: model '{m}' is not in spec/registry.json"));
        }
    }
    for f in &fixtures {
        if let Where::Derived(from) = &f.origin {
            if !fixtures.iter().any(|g| &g.name == from) {
                return Err(format!(
                    "plan: fixture {} derives from unknown {from}",
                    f.name
                ));
            }
        }
    }
    if !fixtures.iter().any(|f| f.name == queue.fixture) {
        return Err(format!(
            "plan: queue fixture {} is not a fixture",
            queue.fixture
        ));
    }
    Ok(Plan {
        repeats,
        models,
        fixtures,
        threads,
        adapters,
        queue,
    })
}

/// The thread counts a run measures on a machine with `cores` available: the default
/// `min(4, cores)` and all of them, without a duplicate.
pub fn thread_counts(settings: &[String], cores: u32) -> Vec<u32> {
    let mut out = Vec::new();
    for s in settings {
        let n = if s == "all" { cores } else { cores.min(4) };
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// Queue shapes `(workers, threads each)` with workers × threads = cores (1×C, 2×C/2, 4×C/4);
/// a shape that does not divide evenly is dropped, never rounded, and so is one with more
/// workers than cores.
pub fn queue_shapes(workers: &[u32], cores: u32) -> Vec<(u32, u32)> {
    workers
        .iter()
        .filter(|&&w| w >= 1 && w <= cores && cores.is_multiple_of(w))
        .map(|&w| (w, cores / w))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = include_str!("../../../../bench/plan.json");

    fn registry() -> Vec<String> {
        let r: Value =
            serde_json::from_str(include_str!("../../../../spec/registry.json")).unwrap();
        r["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn the_committed_plan_is_the_one_in_22() {
        let p = parse(PLAN, &registry()).unwrap();
        assert_eq!(p.repeats, 5);
        assert_eq!(
            p.models,
            [
                "tiny",
                "base",
                "small",
                "large-v3-turbo",
                "large-v3-turbo-q5_0"
            ]
        );
        let names: Vec<&str> = p.fixtures.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            ["en_clean", "en_long_3m", "it_30s", "en_long_3m_mp3"]
        );
        assert_eq!(p.fixtures[1].fallback, Some(("en_clean".to_string(), 180)));
        assert_eq!(
            p.fixtures[2].language, None,
            "it_30s has no language set: the cost of detection"
        );
        assert_eq!(
            p.adapters,
            ["library", "ffi", "process", "whisper-cli"],
            "bucky and whisper-rs are never benchmarked"
        );
        assert_eq!(p.queue.models, ["base", "large-v3-turbo"]);
        assert_eq!(p.queue.workers, [1, 2, 4]);
    }

    #[test]
    fn an_unknown_model_or_adapter_is_refused() {
        let bad = PLAN.replace("\"tiny\"", "\"nope\"");
        assert!(parse(&bad, &registry()).unwrap_err().contains("nope"));
        let bad = PLAN.replace("\"whisper-cli\"", "\"bucky\"");
        assert!(parse(&bad, &registry()).unwrap_err().contains("bucky"));
    }

    #[test]
    fn threads_are_the_default_and_all_cores_without_duplicates() {
        let s = ["default".to_string(), "all".to_string()];
        assert_eq!(thread_counts(&s, 22), [4, 22]);
        assert_eq!(thread_counts(&s, 4), [4]);
        assert_eq!(thread_counts(&s, 2), [2]);
    }

    #[test]
    fn queue_shapes_multiply_out_to_the_available_cores() {
        assert_eq!(queue_shapes(&[1, 2, 4], 8), [(1, 8), (2, 4), (4, 2)]);
        assert_eq!(
            queue_shapes(&[1, 2, 4], 22),
            [(1, 22), (2, 11)],
            "4 does not divide 22: dropped, not rounded"
        );
        assert_eq!(queue_shapes(&[1, 2, 4], 2), [(1, 2), (2, 1)]);
    }
}
