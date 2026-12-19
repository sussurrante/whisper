//! The comparator's verdicts on driver output, through `load_cases` and `judge`.
use conformance::judge::{judge, load_cases, Outcome};
use serde_json::Value;
use std::fs;
use std::path::Path;

const TRANSCRIPT: &str = r#"{"text":"hi","language":"en","language_probability":0.5,"duration_ms":1000,"segments":[{"start_ms":0,"end_ms":900,"text":"hi"}]}"#;
const DIAG_PRETTY: &str =
    include_str!("../../../spec/schemas/examples/diagnostics/valid/first-transcription.json");

struct World {
    dir: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let w = World {
            dir: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(w.cases().join("engine")).unwrap();
        fs::create_dir_all(w.goldens()).unwrap();
        w
    }
    fn cases(&self) -> std::path::PathBuf {
        self.dir.path().join("cases")
    }
    fn goldens(&self) -> std::path::PathBuf {
        self.dir.path().join("goldens")
    }
    fn case(&self, id: &str, extra: &str) {
        let body = format!(
            r#"{{"id":"{id}","spec":"x","since":"1.0","input":{{"kind":"file","fixture":"a.wav"}},"options":{{"model":"base","threads":4}}{extra}}}"#
        );
        fs::write(self.cases().join("engine").join(format!("{id}.json")), body).unwrap();
    }
    fn golden(&self, id: &str, body: &str) {
        fs::write(self.goldens().join(format!("{id}.json")), body).unwrap();
    }
    fn run(&self, package: &str, lines: &[String]) -> Vec<(String, Outcome)> {
        let cases = load_cases(&self.cases()).unwrap();
        judge(&cases, &self.goldens(), package, &lines.join("\n")).outcomes
    }
}

fn diag() -> String {
    serde_json::from_str::<Value>(DIAG_PRETTY)
        .unwrap()
        .to_string()
}

fn ok_line(id: &str, transcript: &str) -> String {
    let d = diag();
    format!(
        r#"{{"case":"{id}","package":"core","adapter":"library","envelope":{{"ok":true,"result":{transcript},"diag":{d}}}}}"#
    )
}

fn err_line(id: &str, code: &str) -> String {
    format!(
        r#"{{"case":"{id}","package":"core","adapter":"library","envelope":{{"ok":false,"error":{{"code":"{code}","message":"m"}}}}}}"#
    )
}

fn skip_line(id: &str, kind: &str) -> String {
    format!(
        r#"{{"case":"{id}","package":"core","adapter":"library","skipped":"{kind}","reason":"r"}}"#
    )
}

fn verdict(o: &[(String, Outcome)], id: &str) -> Outcome {
    o.iter().find(|(c, _)| c == id).unwrap().1.clone()
}

fn failed(o: &Outcome) -> bool {
    matches!(o, Outcome::Fail(_))
}

#[test]
fn a_matching_transcript_passes_and_diagnostics_are_never_compared() {
    let w = World::new();
    w.case("c1", r#","expect":{"golden":true}"#);
    w.golden("c1", TRANSCRIPT);
    let o = w.run("core", &[ok_line("c1", TRANSCRIPT)]);
    assert_eq!(verdict(&o, "c1"), Outcome::Pass);
}

#[test]
fn an_altered_field_fails_and_float_formatting_does_not() {
    let w = World::new();
    w.case("c1", r#","expect":{"golden":true}"#);
    w.golden("c1", TRANSCRIPT);
    let altered = TRANSCRIPT.replace("\"hi\",\"language\"", "\"hI\",\"language\"");
    assert!(failed(&verdict(
        &w.run("core", &[ok_line("c1", &altered)]),
        "c1"
    )));
    let reformatted = TRANSCRIPT.replace("0.5", "5.0e-1");
    assert_eq!(
        verdict(&w.run("core", &[ok_line("c1", &reformatted)]), "c1"),
        Outcome::Pass
    );
}

#[test]
fn key_order_in_the_transcript_is_checked() {
    let w = World::new();
    w.case("c1", r#","expect":{"golden":true}"#);
    w.golden("c1", TRANSCRIPT);
    let swapped = r#"{"language":"en","text":"hi","language_probability":0.5,"duration_ms":1000,"segments":[{"start_ms":0,"end_ms":900,"text":"hi"}]}"#;
    assert!(failed(&verdict(
        &w.run("core", &[ok_line("c1", swapped)]),
        "c1"
    )));
}

#[test]
fn a_failure_envelope_where_a_golden_is_expected_fails() {
    let w = World::new();
    w.case("c1", r#","expect":{"golden":true}"#);
    w.golden("c1", TRANSCRIPT);
    assert!(failed(&verdict(
        &w.run("core", &[err_line("c1", "internal")]),
        "c1"
    )));
}

#[test]
fn a_missing_golden_fails() {
    let w = World::new();
    w.case("c1", r#","expect":{"golden":true}"#);
    assert!(failed(&verdict(
        &w.run("core", &[ok_line("c1", TRANSCRIPT)]),
        "c1"
    )));
}

#[test]
fn an_error_case_compares_the_category_and_never_the_message() {
    let w = World::new();
    w.case("e1", r#","expect":{"error":"invalid_options"}"#);
    assert_eq!(
        verdict(&w.run("core", &[err_line("e1", "invalid_options")]), "e1"),
        Outcome::Pass
    );
    assert!(failed(&verdict(
        &w.run("core", &[err_line("e1", "internal")]),
        "e1"
    )));
    assert!(failed(&verdict(
        &w.run("core", &[ok_line("e1", TRANSCRIPT)]),
        "e1"
    )));
}

#[test]
fn invariants_are_checked_on_every_success() {
    let w = World::new();
    w.case("c1", r#","expect":{"golden":true}"#);
    let bad = TRANSCRIPT.replace("\"end_ms\":900", "\"end_ms\":1200");
    w.golden("c1", &bad);
    assert!(failed(&verdict(
        &w.run("core", &[ok_line("c1", &bad)]),
        "c1"
    )));
}

#[test]
fn missing_duplicate_and_unknown_lines_fail() {
    let w = World::new();
    w.case("c1", r#","expect":{"error":"invalid_options"}"#);
    let none = w.run("core", &[]);
    assert!(failed(&verdict(&none, "c1")));
    let twice = w.run(
        "core",
        &[
            err_line("c1", "invalid_options"),
            err_line("c1", "invalid_options"),
        ],
    );
    assert!(failed(&verdict(&twice, "c1")));
    let unknown = w.run(
        "core",
        &[
            err_line("c1", "invalid_options"),
            err_line("zzz", "internal"),
        ],
    );
    assert!(failed(&verdict(&unknown, "zzz")));
}

#[test]
fn a_line_for_another_package_or_with_extra_keys_fails() {
    let w = World::new();
    w.case("c1", r#","expect":{"error":"invalid_options"}"#);
    let php = err_line("c1", "invalid_options").replace("\"core\"", "\"php\"");
    assert!(failed(&verdict(&w.run("core", &[php]), "c1")));
    let extra = err_line("c1", "invalid_options")
        .replace("\"adapter\"", "\"verdict\":\"pass\",\"adapter\"");
    assert!(failed(&verdict(&w.run("core", &[extra]), "c1")));
}

#[test]
fn skips_are_reported_separately_and_only_when_the_case_allows_them() {
    let w = World::new();
    w.case(
        "env",
        r#","requires":["network:mirror"],"expect":{"error":"invalid_options"}"#,
    );
    w.case(
        "surf",
        r#","requires":["surface:abort"],"expect":{"error":"invalid_options"}"#,
    );
    w.case("plain", r#","expect":{"error":"invalid_options"}"#);
    let o = w.run(
        "php",
        &[
            skip_line("env", "environment").replace("core", "php"),
            skip_line("surf", "not_applicable").replace("core", "php"),
            skip_line("plain", "environment").replace("core", "php"),
        ],
    );
    assert!(matches!(verdict(&o, "env"), Outcome::SkippedEnvironment(_)));
    assert!(matches!(verdict(&o, "surf"), Outcome::NotApplicable(_)));
    assert!(failed(&verdict(&o, "plain")));
    // An environment skip for a surface, or not_applicable for an environment tag, is wrong.
    let o = w.run(
        "php",
        &[
            skip_line("env", "not_applicable").replace("core", "php"),
            skip_line("surf", "environment").replace("core", "php"),
            err_line("plain", "invalid_options").replace("core", "php"),
        ],
    );
    assert!(failed(&verdict(&o, "env")));
    assert!(failed(&verdict(&o, "surf")));
}

#[test]
fn the_core_reference_driver_exposes_every_surface_so_it_may_not_report_not_applicable() {
    let w = World::new();
    w.case(
        "surf",
        r#","requires":["surface:abort"],"expect":{"error":"aborted"}"#,
    );
    let o = w.run("core", &[skip_line("surf", "not_applicable")]);
    assert!(failed(&verdict(&o, "surf")));
}

#[test]
fn a_like_case_is_judged_against_the_sibling_and_non_exact_classes_need_the_external_decoder() {
    let w = World::new();
    w.case("a", r#","expect":{"golden":true}"#);
    w.golden("a", TRANSCRIPT);
    w.case("b", r#","expect":{"like":"a","class":"exact"}"#);
    let altered = TRANSCRIPT.replace("\"hi\",\"language\"", "\"Hi\",\"language\"");
    let o = w.run("core", &[ok_line("a", TRANSCRIPT), ok_line("b", &altered)]);
    assert_eq!(verdict(&o, "a"), Outcome::Pass);
    assert!(failed(&verdict(&o, "b")));
    let o = w.run(
        "core",
        &[ok_line("a", TRANSCRIPT), ok_line("b", TRANSCRIPT)],
    );
    assert_eq!(verdict(&o, "b"), Outcome::Pass);

    // same-words on an engine case, with no external decoder: not allowed (ADR 0008).
    w.case("c", r#","expect":{"like":"a","class":"same-words"}"#);
    let o = w.run(
        "core",
        &[
            ok_line("a", TRANSCRIPT),
            ok_line("b", TRANSCRIPT),
            ok_line("c", &altered),
        ],
    );
    assert!(failed(&verdict(&o, "c")));
    // with it, allowed.
    w.case(
        "c",
        r#","requires":["external_decoder"],"expect":{"like":"a","class":"same-words"}"#,
    );
    let o = w.run(
        "core",
        &[
            ok_line("a", TRANSCRIPT),
            ok_line("b", TRANSCRIPT),
            ok_line("c", &altered),
        ],
    );
    assert_eq!(verdict(&o, "c"), Outcome::Pass);
}

#[test]
fn an_ok_expectation_passes_on_a_success_envelope() {
    let w = World::new();
    fs::create_dir_all(w.cases().join("models")).unwrap();
    fs::write(
        w.cases().join("models/op.json"),
        r#"{"id":"op","spec":"x","since":"1.0","op":"prune","expect":{"ok":true}}"#,
    )
    .unwrap();
    let line = r#"{"case":"op","package":"core","adapter":"library","envelope":{"ok":true,"result":null,"diag":null}}"#;
    let cases = load_cases(&w.cases()).unwrap();
    let r = judge(&cases, &w.goldens(), "core", line);
    assert_eq!(r.outcomes[0].1, Outcome::Pass);
}

#[test]
fn load_cases_requires_the_id_to_match_the_file_and_a_known_group() {
    let w = World::new();
    fs::write(
        w.cases().join("engine/x.json"),
        r#"{"id":"y","spec":"s","since":"1.0"}"#,
    )
    .unwrap();
    assert!(load_cases(&w.cases()).is_err());
    fs::remove_file(w.cases().join("engine/x.json")).unwrap();
    fs::create_dir_all(w.cases().join("nonsense")).unwrap();
    fs::write(
        w.cases().join("nonsense/z.json"),
        r#"{"id":"z","spec":"s","since":"1.0"}"#,
    )
    .unwrap();
    assert!(load_cases(Path::new(&w.cases())).is_err());
}

#[test]
fn a_duplicate_key_in_a_driver_line_fails() {
    let w = World::new();
    w.case("e1", r#","expect":{"error":"invalid_options"}"#);
    let dup = r#"{"case":"e1","package":"core","adapter":"library","envelope":{"ok":false,"error":{"code":"internal","message":"m","code":"invalid_options"}}}"#;
    let o = w.run("core", &[dup.to_string()]);
    match verdict(&o, "e1") {
        Outcome::Fail(m) => assert!(m.contains("duplicate key"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_unparseable_line_is_reported_as_not_json() {
    let w = World::new();
    w.case("e1", r#","expect":{"error":"invalid_options"}"#);
    let o = w.run("core", &["{not json".to_string()]);
    assert!(
        o.iter().any(|(id, o)| id.starts_with("line ")
            && matches!(o, Outcome::Fail(m) if m.contains("not JSON"))),
        "{o:?}"
    );
    match verdict(&o, "e1") {
        Outcome::Fail(m) => assert!(m.contains("not JSON"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn envelopes_are_validated_against_the_schemas() {
    let w = World::new();
    w.case("e1", r#","expect":{"error":"invalid_options"}"#);
    // A failure envelope with a junk key, an unknown category, and a malformed Transcript.
    let junk = r#"{"case":"e1","package":"core","adapter":"library","envelope":{"ok":false,"error":{"code":"invalid_options","message":"m"},"extra":1}}"#;
    assert!(failed(&verdict(&w.run("core", &[junk.to_string()]), "e1")));
    let cat = err_line("e1", "not_a_category");
    assert!(failed(&verdict(&w.run("core", &[cat]), "e1")));

    w.case("a", r#","expect":{"golden":true}"#);
    w.golden("a", TRANSCRIPT);
    w.case(
        "b",
        r#","requires":["external_decoder"],"expect":{"like":"a","class":"same-words"}"#,
    );
    let bad = r#"{"text":"hi","language":"en","duration_ms":1000,"segments":[]}"#; // no language_probability
    let o = w.run(
        "core",
        &[
            ok_line("a", TRANSCRIPT),
            ok_line("b", bad),
            err_line("e1", "invalid_options"),
        ],
    );
    assert!(failed(&verdict(&o, "b")));
}
