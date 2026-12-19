//! The normative schemas the comparator validates driver lines against, embedded from
//! `spec/schemas/` so the comparator needs nothing but itself at run time.
use serde_json::Value;
use std::sync::OnceLock;

const SCHEMAS: [&str; 6] = [
    include_str!("../../../spec/schemas/driver-output.schema.json"),
    include_str!("../../../spec/schemas/envelope.schema.json"),
    include_str!("../../../spec/schemas/transcript.schema.json"),
    include_str!("../../../spec/schemas/diagnostics.schema.json"),
    include_str!("../../../spec/schemas/errors.schema.json"),
    include_str!("../../../spec/schemas/golden-manifest.schema.json"),
];

fn build(root_index: usize) -> jsonschema::Validator {
    let docs: Vec<Value> = SCHEMAS
        .iter()
        .map(|s| serde_json::from_str(s).expect("embedded schema is JSON"))
        .collect();
    let mut registry = jsonschema::Registry::new();
    for d in &docs {
        registry = registry
            .add(d["$id"].as_str().expect("schema $id"), d.clone())
            .expect("schema registers");
    }
    let registry = registry.prepare().expect("schemas resolve");
    jsonschema::options()
        .with_registry(&registry)
        .build(&docs[root_index])
        .expect("schema compiles")
}

/// Validate one driver output line; `Err` carries the first problem.
pub fn check_driver_line(line: &Value) -> Result<(), String> {
    static V: OnceLock<jsonschema::Validator> = OnceLock::new();
    first_error(V.get_or_init(|| build(0)), line)
}

/// Validate a goldens `MANIFEST.json`.
pub fn check_manifest(manifest: &Value) -> Result<(), String> {
    static V: OnceLock<jsonschema::Validator> = OnceLock::new();
    first_error(V.get_or_init(|| build(5)), manifest)
}

fn first_error(v: &jsonschema::Validator, value: &Value) -> Result<(), String> {
    match v.iter_errors(value).next() {
        None => Ok(()),
        Some(e) => Err(e.to_string()),
    }
}
