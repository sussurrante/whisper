//! The comparator's verdicts on driver output, through `load_cases` and `judge`.
use conformance::judge::{judge, judge_with, load_cases, Evidence, Outcome};
use serde_json::json;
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

// ---- model-management evidence: the cache layout, the mirror's requests, a list's entries ----

const SHA: &str = "ab";

/// A cache root per case id under `roots`, a registry whose only model has hash `SHA`.
struct Ops {
    w: World,
}

impl Ops {
    fn new(case: &str) -> Ops {
        let w = World::new();
        fs::create_dir_all(w.cases().join("models")).unwrap();
        fs::write(w.cases().join("models/op.json"), case.replace("ID", "op")).unwrap();
        fs::write(
            w.dir.path().join("registry.json"),
            json!({"models":[{"id":"tiny","sha256":SHA,"size":4,"source":{"file":"f"}}]})
                .to_string(),
        )
        .unwrap();
        Ops { w }
    }
    fn root(&self) -> std::path::PathBuf {
        self.w.dir.path().join("roots/op")
    }
    fn put(&self, rel: &str, bytes: &[u8]) {
        let p = self.root().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
    fn judge(&self, envelope: &str, log: Vec<Value>) -> Outcome {
        let cases = load_cases(&self.w.cases()).unwrap();
        let line =
            format!(r#"{{"case":"op","package":"php","adapter":"ffi","envelope":{envelope}}}"#);
        let ev = Evidence {
            registry: self.w.dir.path().join("registry.json"),
            cache_roots: self.w.dir.path().join("roots"),
            mirror_log: log,
            core: None,
        };
        judge_with(&cases, &self.w.goldens(), "php", &line, Some(&ev))
            .outcomes
            .remove(0)
            .1
    }
}

const OK_NULL: &str = r#"{"ok":true,"result":null,"diag":null}"#;

fn entry(range: Option<&str>, status: u16, auth: bool) -> Value {
    json!({"case":"op","method":"GET","range":range,"status":status,"auth":auth})
}

#[test]
fn a_cache_layout_is_judged_against_the_case_roots_cache_after() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],
            "cache_after":{"models/tiny/{sha256}.bin":4,"models/tiny/{sha256}.bin.part":null},"expect":{"ok":true}}"#,
    );
    assert!(failed(&o.judge(OK_NULL, vec![])), "an empty cache passed");
    o.put("models/tiny/ab.bin", b"1234");
    assert_eq!(o.judge(OK_NULL, vec![]), Outcome::Pass);
    o.put("models/tiny/ab.bin.part", b"1");
    assert!(failed(&o.judge(OK_NULL, vec![])), "a leftover .part passed");
}

#[test]
fn a_cache_layout_is_still_checked_when_the_op_failed_as_expected() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],
            "cache_after":{"models/tiny/{sha256}.bin.part":2},"expect":{"error":"download_failed"}}"#,
    );
    let failure = r#"{"ok":false,"error":{"code":"download_failed","message":"m"}}"#;
    assert!(failed(&o.judge(failure, vec![])));
    o.put("models/tiny/ab.bin.part", b"12");
    assert_eq!(o.judge(failure, vec![]), Outcome::Pass);
}

#[test]
fn requests_must_match_the_mirrors_log_for_the_case_in_order() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],
            "requests":[{"range":"bytes=2-","status":206}],"expect":{"ok":true}}"#,
    );
    assert_eq!(
        o.judge(OK_NULL, vec![entry(Some("bytes=2-"), 206, false)]),
        Outcome::Pass
    );
    // a restart instead of a resume
    assert!(failed(&o.judge(OK_NULL, vec![entry(None, 200, false)])));
    // an extra fetch
    assert!(failed(&o.judge(
        OK_NULL,
        vec![entry(Some("bytes=2-"), 206, false), entry(None, 200, false)]
    )));
    // another case's request is not this case's
    let mut other = entry(Some("bytes=2-"), 206, false);
    other["case"] = json!("elsewhere");
    assert!(failed(&o.judge(OK_NULL, vec![other])));
    assert!(
        failed(&o.judge(OK_NULL, vec![])),
        "no request at all passed"
    );
}

#[test]
fn auth_in_a_request_expectation_is_compared_only_when_given() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],
            "requests":[{"range":null,"status":200,"auth":true}],"expect":{"ok":true}}"#,
    );
    assert_eq!(
        o.judge(OK_NULL, vec![entry(None, 200, true)]),
        Outcome::Pass
    );
    assert!(failed(&o.judge(OK_NULL, vec![entry(None, 200, false)])));
}

#[test]
fn an_empty_requests_list_asserts_that_nothing_was_fetched() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],
            "requests":[],"expect":{"ok":true}}"#,
    );
    assert_eq!(o.judge(OK_NULL, vec![]), Outcome::Pass);
    assert!(failed(&o.judge(OK_NULL, vec![entry(None, 200, false)])));
}

#[test]
fn a_lists_includes_must_each_appear_in_the_result_models() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"list","requires":["network:mirror"],
            "expect":{"ok":true,"includes":[{"id":"tiny","state":"stale"}]}}"#,
    );
    let with = r#"{"ok":true,"result":{"models":[{"id":"tiny","state":"missing"},{"id":"tiny","state":"stale"}]},"diag":null}"#;
    let without =
        r#"{"ok":true,"result":{"models":[{"id":"tiny","state":"missing"}]},"diag":null}"#;
    assert_eq!(o.judge(with, vec![]), Outcome::Pass);
    assert!(failed(&o.judge(without, vec![])));
}

#[test]
fn evidence_the_case_asks_for_but_the_judge_was_not_given_is_a_failure() {
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],
            "cache_after":{"models/tiny/{sha256}.bin":4},"expect":{"ok":true}}"#,
    );
    let cases = load_cases(&o.w.cases()).unwrap();
    let line = format!(r#"{{"case":"op","package":"php","adapter":"ffi","envelope":{OK_NULL}}}"#);
    let r = judge(&cases, &o.w.goldens(), "php", &line);
    assert!(failed(&r.outcomes[0].1));
}

#[test]
fn includes_are_judged_even_without_evidence() {
    // A list case that asks for nothing but `includes` must not pass any ok envelope.
    let o = Ops::new(
        r#"{"id":"ID","spec":"x","since":"1.0","op":"list","requires":["network:mirror"],
            "expect":{"ok":true,"includes":[{"id":"tiny","state":"stale"}]}}"#,
    );
    let cases = load_cases(&o.w.cases()).unwrap();
    let judge_line = |envelope: &str| {
        let line =
            format!(r#"{{"case":"op","package":"php","adapter":"ffi","envelope":{envelope}}}"#);
        judge(&cases, &o.w.goldens(), "php", &line)
            .outcomes
            .remove(0)
            .1
    };
    assert!(
        failed(&judge_line(OK_NULL)),
        "an ok envelope with no result passed"
    );
    let with = r#"{"ok":true,"result":{"models":[{"id":"tiny","state":"stale"}]},"diag":null}"#;
    assert_eq!(judge_line(with), Outcome::Pass);
}

#[test]
fn a_transcribe_case_with_requests_is_judged_on_them_too() {
    // A load never fetches: the case asserts no request reached the mirror.
    let case = r#"{"id":"ID","spec":"x","since":"1.0","options":{"model":"tiny","threads":1},
        "input":{"kind":"file","fixture":"f.wav"},"requires":["network:mirror"],"requests":[],
        "expect":{"error":"core_not_installed"}}"#;
    let o = Ops::new(case);
    let failure = r#"{"ok":false,"error":{"code":"core_not_installed","message":"m"}}"#;
    assert_eq!(o.judge(failure, vec![]), Outcome::Pass);
    assert!(
        failed(&o.judge(failure, vec![entry(None, 200, false)])),
        "a request made during a load passed"
    );
    // The error category is still judged.
    let other = r#"{"ok":false,"error":{"code":"model_missing","message":"m"}}"#;
    assert!(failed(&o.judge(other, vec![])));
}
