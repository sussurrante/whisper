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
    let mut validators = std::collections::HashMap::new();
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
        validators.insert(name.clone(), validator.clone());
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
    problems.extend(check_conformance(&spec.join("conformance"), &validators));
    problems
}

/// The conformance suite's own files (#12 Q11): every case validates against the case
/// schema, every golden against the Transcript schema, every `like` target exists, and
/// `FIXTURES.md` lists every committed fixture and every fixture a case names.
fn check_conformance(
    dir: &Path,
    validators: &std::collections::HashMap<String, jsonschema::Validator>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !dir.is_dir() {
        return problems;
    }
    let (Some(case_v), Some(transcript_v)) = (validators.get("case"), validators.get("transcript"))
    else {
        return vec!["conformance: the case or transcript schema is missing".into()];
    };
    let mut ids = Vec::new();
    let mut golden_cases = Vec::new();
    let mut likes = Vec::new();
    let mut named_fixtures = std::collections::BTreeSet::new();
    for group in subdirs(&dir.join("cases")) {
        for file in sorted(&group, ".json").unwrap_or_default() {
            let label = format!("case {}/{}", file_name(&group), file_name(&file));
            let case = match load(&file) {
                Ok(c) => c,
                Err(e) => {
                    problems.push(e);
                    continue;
                }
            };
            if !case_v.is_valid(&case) {
                problems.push(format!("{label}: {}", first_error(case_v, &case)));
            }
            if case["id"].as_str().map(|i| format!("{i}.json")) != Some(file_name(&file)) {
                problems.push(format!("{label}: id must equal the file name"));
            }
            if let Some(id) = case["id"].as_str() {
                if ids.iter().any(|i| i == id) {
                    problems.push(format!("{label}: duplicate case id '{id}'"));
                }
                ids.push(id.to_string());
            }
            if case["expect"]["golden"] == true {
                if let Some(id) = case["id"].as_str() {
                    golden_cases.push(id.to_string());
                }
            }
            if let Some(l) = case["expect"]["like"].as_str() {
                likes.push((label.clone(), l.to_string()));
                // ADR 0008: a tolerance class only where bytes legitimately move.
                let requires_decoder = case["requires"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|t| t == "external_decoder"));
                if case["expect"]["class"] != "exact" && !requires_decoder {
                    problems.push(format!(
                        "{label}: a tolerance class other than exact is allowed only on cases requiring the external decoder (ADR 0008)"
                    ));
                }
            }
            if let Some(f) = case["input"]["fixture"].as_str() {
                named_fixtures.insert((label, f.to_string()));
            }
        }
    }
    for (label, like) in likes {
        if !ids.contains(&like) {
            problems.push(format!("{label}: like target '{like}' does not exist"));
        }
    }
    let listing = fs::read_to_string(dir.join("fixtures/FIXTURES.md")).unwrap_or_default();
    for f in sorted(&dir.join("fixtures"), "").unwrap_or_default() {
        let n = file_name(&f);
        if n != "FIXTURES.md" && !listing.contains(&format!("`{n}`")) {
            problems.push(format!("fixtures/{n} is not listed in FIXTURES.md"));
        }
    }
    for (label, f) in named_fixtures {
        if !listing.contains(&format!("`{f}`")) {
            problems.push(format!("{label}: fixture {f} is not listed in FIXTURES.md"));
        }
    }
    // Goldens: goldens/<core-version>/<target>/<case-id>.json, beside a MANIFEST.json that
    // records each golden's SHA-256. A hand-edited golden, released or not, fails here.
    let manifest_v = validators.get("golden-manifest");
    for version in subdirs(&dir.join("goldens")) {
        for target in subdirs(&version) {
            let at = format!("goldens/{}/{}", file_name(&version), file_name(&target));
            let mut present = Vec::new();
            for g in sorted(&target, ".json").unwrap_or_default() {
                let n = file_name(&g);
                if n == "MANIFEST.json" {
                    continue;
                }
                match load(&g) {
                    Err(e) => problems.push(e),
                    Ok(v) if !transcript_v.is_valid(&v) => {
                        problems.push(format!("{at}/{n}: {}", first_error(transcript_v, &v)))
                    }
                    Ok(_) => {}
                }
                let id = n.trim_end_matches(".json");
                if !ids.iter().any(|i| i == id) {
                    problems.push(format!("{at}/{n}: no such case"));
                }
                present.push(id.to_string());
            }
            let manifest = match load(&target.join("MANIFEST.json")) {
                Ok(m) => m,
                Err(_) => {
                    problems.push(format!("{at}: no MANIFEST.json"));
                    continue;
                }
            };
            if let Some(mv) = manifest_v {
                if !mv.is_valid(&manifest) {
                    problems.push(format!(
                        "{at}/MANIFEST.json: {}",
                        first_error(mv, &manifest)
                    ));
                    continue;
                }
            }
            if manifest["core_version"] != file_name(&version).as_str()
                || manifest["target"] != file_name(&target).as_str()
            {
                problems.push(format!(
                    "{at}/MANIFEST.json: core_version and target must match the directory (core_version, target)"
                ));
            }
            let recorded = manifest["goldens"].as_object().cloned().unwrap_or_default();
            for id in &present {
                match (recorded.get(id).and_then(|h| h.as_str()), fs::read(target.join(format!("{id}.json")))) {
                    (Some(h), Ok(bytes)) if sha256_hex(&bytes) == h => {}
                    (Some(_), _) => problems.push(format!(
                        "{at}/{id}.json: its SHA-256 differs from MANIFEST.json (a golden is never edited by hand)"
                    )),
                    (None, _) => problems.push(format!("{at}/{id}.json: not recorded in MANIFEST.json")),
                }
            }
            for id in recorded.keys().filter(|k| !present.contains(k)) {
                problems.push(format!(
                    "{at}/{id}.json: recorded in MANIFEST.json but missing"
                ));
            }
            if manifest["released"] != true {
                for id in golden_cases.iter().filter(|c| !present.contains(c)) {
                    problems.push(format!("{at}: no golden for case '{id}'; run `cargo xtask conformance core --bless`"));
                }
            }
        }
    }
    problems
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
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

    /// The real `spec/schemas` plus a scratch `conformance/` tree.
    fn with_real_schemas(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = tree(name, files);
        let real = crate::root::find_root().unwrap().join("spec/schemas");
        let dest = root.join("spec/schemas");
        fs::create_dir_all(&dest).unwrap();
        for e in fs::read_dir(real).unwrap().flatten() {
            if e.path().is_file() {
                fs::copy(e.path(), dest.join(e.file_name())).unwrap();
            }
        }
        // `check` demands examples for each schema; reuse the real ones.
        let ex = crate::root::find_root()
            .unwrap()
            .join("spec/schemas/examples");
        copy_dir(&ex, &dest.join("examples"));
        root
    }

    fn copy_dir(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap().flatten() {
            if e.path().is_dir() {
                copy_dir(&e.path(), &to.join(e.file_name()));
            } else {
                fs::copy(e.path(), to.join(e.file_name())).unwrap();
            }
        }
    }

    const CASE: &str = r#"{"id":"a","spec":"x","since":"1.0","input":{"kind":"file","fixture":"f.wav"},"options":{"model":"base","threads":4},"expect":{"golden":true}}"#;
    const TRANSCRIPT: &str =
        r#"{"text":"","language":null,"language_probability":null,"duration_ms":0,"segments":[]}"#;

    fn sha(text: &str) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn manifest(released: bool, goldens: &[(&str, &str)]) -> String {
        let g: Vec<String> = goldens
            .iter()
            .map(|(id, t)| format!("\"{id}\":\"{}\"", sha(t)))
            .collect();
        format!(
            r#"{{"core_version":"0.0.0","engine_commit":"{}","target":"t","released":{released},"models":{{}},"fixtures":{{}},"goldens":{{{}}}}}"#,
            "0".repeat(40),
            g.join(",")
        )
    }

    fn goldens_tree(name: &str, released: bool, golden: &str, recorded: &str) -> PathBuf {
        with_real_schemas(
            name,
            &[
                ("conformance/cases/engine/a.json", CASE),
                ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                ("conformance/fixtures/f.wav", "RIFF"),
                ("conformance/goldens/0.0.0/t/a.json", golden),
                (
                    "conformance/goldens/0.0.0/t/MANIFEST.json",
                    &manifest(released, &[("a", recorded)]),
                ),
            ],
        )
    }

    #[test]
    fn a_golden_that_no_longer_matches_its_manifest_hash_is_reported() {
        for released in [true, false] {
            let root = goldens_tree("hash", released, TRANSCRIPT, "something else");
            let p = check(&root).join("\n");
            assert!(
                p.contains("goldens/0.0.0/t/a.json") && p.contains("SHA-256"),
                "{p}"
            );
        }
        assert_eq!(
            check(&goldens_tree("hash-ok", true, TRANSCRIPT, TRANSCRIPT)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_manifest_that_breaks_its_schema_or_its_path_is_reported() {
        let root = with_real_schemas(
            "manifest-bad",
            &[
                ("conformance/cases/engine/a.json", CASE),
                ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                ("conformance/fixtures/f.wav", "RIFF"),
                ("conformance/goldens/0.0.0/t/a.json", TRANSCRIPT),
                (
                    "conformance/goldens/0.0.0/t/MANIFEST.json",
                    r#"{"released":"yes"}"#,
                ),
                ("conformance/goldens/0.0.1/t/a.json", TRANSCRIPT),
                (
                    "conformance/goldens/0.0.1/t/MANIFEST.json",
                    &manifest(false, &[("a", TRANSCRIPT)]),
                ),
            ],
        );
        let p = check(&root).join("\n");
        assert!(p.contains("goldens/0.0.0/t/MANIFEST.json"), "{p}");
        assert!(
            p.contains("goldens/0.0.1/t") && p.contains("core_version"),
            "{p}"
        );
    }

    #[test]
    fn an_unreleased_goldens_dir_needs_a_golden_for_every_golden_case() {
        let root = with_real_schemas(
            "missing-golden",
            &[
                ("conformance/cases/engine/a.json", CASE),
                ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                ("conformance/fixtures/f.wav", "RIFF"),
                (
                    "conformance/goldens/0.0.0/t/MANIFEST.json",
                    &manifest(false, &[]),
                ),
            ],
        );
        let p = check(&root).join("\n");
        assert!(p.contains("no golden for case 'a'"), "{p}");
    }

    #[test]
    fn a_tolerance_class_is_allowed_only_on_like_cases_requiring_the_external_decoder() {
        let like = |extra: &str, class: &str| {
            format!(
                r#"{{"id":"b","spec":"x","since":"1.0","input":{{"kind":"file","fixture":"f.wav"}},"options":{{"model":"base","threads":4}}{extra},"expect":{{"like":"a","class":"{class}"}}}}"#
            )
        };
        for (extra, class, ok) in [
            ("", "exact", true),
            ("", "same-words", false),
            (r#","requires":["external_decoder"]"#, "wer:0.1", true),
            (r#","requires":["external_decoder"]"#, "same-words", true),
        ] {
            let root = with_real_schemas(
                "tolerance",
                &[
                    ("conformance/cases/engine/a.json", CASE),
                    ("conformance/cases/engine/b.json", &like(extra, class)),
                    ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                    ("conformance/fixtures/f.wav", "RIFF"),
                ],
            );
            let p = check(&root).join("\n");
            assert_eq!(!p.contains("external decoder"), ok, "{extra} {class}: {p}");
        }
    }

    #[test]
    fn a_consistent_conformance_tree_passes() {
        let root = with_real_schemas(
            "conf-ok",
            &[
                ("conformance/cases/engine/a.json", CASE),
                ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                ("conformance/fixtures/f.wav", "RIFF"),
                ("conformance/goldens/0.0.0/t/a.json", TRANSCRIPT),
                (
                    "conformance/goldens/0.0.0/t/MANIFEST.json",
                    &manifest(false, &[("a", TRANSCRIPT)]),
                ),
            ],
        );
        assert_eq!(check(&root), Vec::<String>::new());
    }

    #[test]
    fn a_case_id_used_in_two_groups_is_reported() {
        let root = with_real_schemas(
            "dup-id",
            &[
                ("conformance/cases/engine/a.json", CASE),
                ("conformance/cases/decoding/a.json", CASE),
                ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                ("conformance/fixtures/f.wav", "RIFF"),
            ],
        );
        let p = check(&root).join("\n");
        assert!(p.contains("duplicate case id 'a'"), "{p}");
    }

    #[test]
    fn conformance_files_that_break_the_rules_are_reported() {
        let root = with_real_schemas(
            "conf-bad",
            &[
                (
                    "conformance/cases/engine/a.json",
                    &CASE.replace("\"threads\":4", "\"threads\":0"),
                ),
                (
                    "conformance/cases/engine/b.json",
                    r#"{"id":"b","spec":"x","since":"1.0","input":{"kind":"file","fixture":"g.wav"},"options":{"model":"base","threads":4},"expect":{"like":"nope","class":"exact"}}"#,
                ),
                ("conformance/fixtures/FIXTURES.md", "- `f.wav`: x"),
                ("conformance/fixtures/stray.wav", "RIFF"),
                ("conformance/goldens/0.0.0/t/a.json", r#"{"text":1}"#),
            ],
        );
        let p = check(&root).join("\n");
        for needle in [
            "case engine/a.json",
            "like target 'nope'",
            "fixture g.wav is not listed",
            "fixtures/stray.wav is not listed",
            "goldens/0.0.0/t/a.json",
            "no MANIFEST.json",
        ] {
            assert!(p.contains(needle), "missing {needle:?} in:\n{p}");
        }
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
