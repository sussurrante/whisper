//! Spec schema harness: every schema under `spec/schemas/` must accept its
//! hand-written valid examples and reject its invalid ones.
//!
//! Layout (the convention other spec tickets reuse):
//! - `spec/schemas/<name>.schema.json`
//! - `spec/schemas/examples/<name>/valid/*.json` must validate
//! - `spec/schemas/examples/<name>/invalid/*.json` must be rejected
//! - `spec/<name>.json`, when present, is validated against `<name>.schema.json`

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Check every schema under `<root>/spec`; returns one message per problem.
pub fn check(root: &Path) -> Vec<String> {
    let spec = root.join("spec");
    let schemas = spec.join("schemas");
    let mut problems = Vec::new();
    let Some(files) = sorted(&schemas, ".schema.json") else {
        return vec![format!("{}: no schemas directory", schemas.display())];
    };
    // All schemas share one registry so they can `$ref` each other by `$id`.
    let mut registry = jsonschema::Registry::new();
    let mut loaded = Vec::new();
    for file in &files {
        match load(file) {
            Ok(schema) => {
                if let Some(id) = schema.get("$id").and_then(Value::as_str) {
                    registry = match registry.add(id, schema.clone()) {
                        Ok(r) => r,
                        Err(e) => return vec![format!("{}: {e}", file.display())],
                    };
                }
                loaded.push((file, schema));
            }
            Err(e) => problems.push(e),
        }
    }
    let registry = match registry.prepare() {
        Ok(r) => r,
        Err(e) => return vec![format!("schema registry: {e}")],
    };
    for (file, schema) in loaded {
        let name = file_name(file).trim_end_matches(".schema.json").to_string();
        let validator = match jsonschema::options()
            .with_registry(&registry)
            .build(&schema)
            .map_err(|e| format!("{}: bad schema: {e}", file.display()))
        {
            Ok(v) => v,
            Err(e) => {
                problems.push(e);
                continue;
            }
        };
        let examples = schemas.join("examples").join(&name);
        for (kind, want_valid) in [("valid", true), ("invalid", false)] {
            let dir = examples.join(kind);
            let found = sorted(&dir, ".json").unwrap_or_default();
            if found.is_empty() {
                problems.push(format!("{name}: no {kind} examples in {}", dir.display()));
            }
            for ex in found {
                let label = format!("{name}: examples/{kind}/{}", file_name(&ex));
                match load(&ex) {
                    Err(e) => problems.push(e),
                    Ok(v) if validator.is_valid(&v) != want_valid => problems.push(format!(
                        "{label} should be {}{}",
                        if want_valid { "accepted: " } else { "rejected" },
                        if want_valid {
                            first_error(&validator, &v)
                        } else {
                            String::new()
                        }
                    )),
                    Ok(_) => {}
                }
            }
        }
        let doc = spec.join(format!("{name}.json"));
        if doc.exists() {
            match load(&doc) {
                Err(e) => problems.push(e),
                Ok(v) if !validator.is_valid(&v) => problems.push(format!(
                    "{name}.json does not match its schema: {}",
                    first_error(&validator, &v)
                )),
                Ok(_) => {}
            }
        }
    }
    problems
}

fn first_error(validator: &jsonschema::Validator, value: &Value) -> String {
    validator
        .iter_errors(value)
        .next()
        .map(|e| e.to_string())
        .unwrap_or_default()
}

fn load(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: invalid JSON: {e}", path.display()))
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// Files in `dir` ending in `suffix`, sorted; `None` if `dir` can't be read.
fn sorted(dir: &Path, suffix: &str) -> Option<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && file_name(p).ends_with(suffix))
        .collect();
    v.sort();
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A throwaway `spec/` tree built from (relative path, content) pairs.
    fn tree(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("xtask-spec-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (rel, content) in files {
            let path = root.join("spec").join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
        root
    }

    const SCHEMA: &str =
        r#"{"type":"object","required":["a"],"properties":{"a":{"type":"integer"}}}"#;

    #[test]
    fn accepts_a_schema_whose_examples_behave() {
        let root = tree(
            "ok",
            &[
                ("schemas/t.schema.json", SCHEMA),
                ("schemas/examples/t/valid/one.json", r#"{"a":1}"#),
                ("schemas/examples/t/invalid/one.json", r#"{"a":"x"}"#),
            ],
        );
        assert_eq!(check(&root), Vec::<String>::new());
    }

    #[test]
    fn reports_a_valid_example_that_is_rejected() {
        let root = tree(
            "bad-valid",
            &[
                ("schemas/t.schema.json", SCHEMA),
                ("schemas/examples/t/valid/one.json", r#"{"a":"x"}"#),
                ("schemas/examples/t/invalid/one.json", r#"{"a":"x"}"#),
            ],
        );
        let problems = check(&root);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("valid/one.json"));
    }

    #[test]
    fn reports_an_invalid_example_that_is_accepted() {
        let root = tree(
            "bad-invalid",
            &[
                ("schemas/t.schema.json", SCHEMA),
                ("schemas/examples/t/valid/one.json", r#"{"a":1}"#),
                ("schemas/examples/t/invalid/one.json", r#"{"a":2}"#),
            ],
        );
        let problems = check(&root);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("invalid/one.json"));
    }

    #[test]
    fn requires_both_kinds_of_example() {
        let root = tree("missing", &[("schemas/t.schema.json", SCHEMA)]);
        assert_eq!(check(&root).len(), 2);
    }

    #[test]
    fn validates_the_document_named_after_a_schema() {
        let root = tree(
            "doc",
            &[
                ("schemas/t.schema.json", SCHEMA),
                ("schemas/examples/t/valid/one.json", r#"{"a":1}"#),
                ("schemas/examples/t/invalid/one.json", r#"{"a":"x"}"#),
                ("t.json", r#"{"a":"nope"}"#),
            ],
        );
        let problems = check(&root);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("t.json"));
    }

    // The real specification.

    /// The 26 categories of #19 Q1, in order, with `core_version_mismatch`.
    const CATEGORIES: [(&str, &str); 26] = [
        ("invalid_options", "usage"),
        ("unknown_model", "usage"),
        ("audio_unreadable", "audio"),
        ("audio_unsupported", "audio"),
        ("audio_corrupt", "audio"),
        ("decoder_failed", "audio"),
        ("model_missing", "model"),
        ("model_corrupt", "model"),
        ("model_format_unsupported", "model"),
        ("model_load_failed", "model"),
        ("download_failed", "model_management"),
        ("verification_failed", "model_management"),
        ("insufficient_disk_space", "model_management"),
        ("offline", "model_management"),
        ("cache_unusable", "model_management"),
        ("core_not_installed", "native_core"),
        ("core_verification_failed", "native_core"),
        ("core_version_mismatch", "native_core"),
        ("platform_unsupported", "native_core"),
        ("cpu_unsupported", "native_core"),
        ("adapter_unavailable", "native_core"),
        ("aborted", "run_outcome"),
        ("timeout", "run_outcome"),
        ("inference_failed", "run_outcome"),
        ("core_crashed", "run_outcome"),
        ("internal", "run_outcome"),
    ];

    /// #12 Q10: these are asserted by the shared suite; the rest are package-tested.
    const PACKAGE_TESTED: [&str; 8] = [
        "core_crashed",
        "platform_unsupported",
        "cpu_unsupported",
        "core_version_mismatch",
        "adapter_unavailable",
        "insufficient_disk_space",
        "inference_failed",
        "internal",
    ];

    fn spec_json(rel: &str) -> Value {
        load(&crate::root::find_root().unwrap().join("spec").join(rel)).unwrap()
    }

    #[test]
    fn every_spec_schema_validates_its_examples() {
        assert_eq!(
            check(&crate::root::find_root().unwrap()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn errors_json_lists_exactly_the_26_categories_with_group_and_test_mode() {
        let doc = spec_json("errors.json");
        let got: Vec<(String, String, String)> = doc["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["code"].as_str().unwrap().into(),
                    c["group"].as_str().unwrap().into(),
                    c["test"].as_str().unwrap().into(),
                )
            })
            .collect();
        let want: Vec<(String, String, String)> = CATEGORIES
            .iter()
            .map(|(code, group)| {
                let mode = if PACKAGE_TESTED.contains(code) {
                    "package-tested"
                } else {
                    "conformance"
                };
                (code.to_string(), group.to_string(), mode.to_string())
            })
            .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn the_category_enum_is_defined_once_and_matches_errors_json() {
        let listed: Vec<&str> = CATEGORIES.iter().map(|c| c.0).collect();
        let defs = spec_json("schemas/errors.schema.json");
        let defined: Vec<&str> = defs["$defs"]["category"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(defined, listed);
        // No other schema carries its own copy of a category code.
        for name in ["envelope", "case", "driver-output"] {
            let text = fs::read_to_string(
                crate::root::find_root()
                    .unwrap()
                    .join(format!("spec/schemas/{name}.schema.json")),
            )
            .unwrap();
            assert!(
                !text.contains("\"core_crashed\""),
                "{name} copies the category enum"
            );
        }
    }

    #[test]
    fn errors_json_has_the_six_groups() {
        let doc = spec_json("errors.json");
        let groups: Vec<&str> = doc["groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["id"].as_str().unwrap())
            .collect();
        assert_eq!(
            groups,
            [
                "usage",
                "audio",
                "model",
                "model_management",
                "native_core",
                "run_outcome"
            ]
        );
    }
}
