//! `cargo xtask release drift`: the drift report, for the maintainer to sign off.
mod common;
use common::*;

fn t(text: &str, lang_p: f64) -> String {
    format!(
        "{{\"text\":{},\"language\":\"en\",\"language_probability\":{lang_p},\"duration_ms\":11000,\"segments\":[]}}\n",
        serde_json::to_string(text).unwrap()
    )
}

fn drift(root: &std::path::Path) -> std::process::Output {
    xtask(&[
        "release",
        "drift",
        "--goldens-root",
        root.to_str().unwrap(),
        "--previous",
        "1.0.0",
        "--new",
        "1.1.0",
    ])
}

fn row<'a>(report: &'a str, target: &str, case: &str) -> &'a str {
    report
        .lines()
        .find(|l| {
            l.starts_with('|')
                && l.contains(&format!("| {target} |"))
                && l.contains(&format!("| {case} |"))
        })
        .unwrap_or_else(|| panic!("no row for {target}/{case} in:\n{report}"))
}

#[test]
fn it_classifies_each_golden_by_the_tightest_tolerance_class_that_holds() {
    let d = tempfile::tempdir().unwrap();
    let old = [
        ("same", t("And so my fellow Americans.", 0.99)),
        ("punct", t("And so my fellow Americans.", 0.99)),
        (
            "one_word",
            t("ask not what your country can do for you", 0.99),
        ),
        ("other", t("ask not what your country can do for you", 0.99)),
        ("gone", t("x", 0.99)),
    ];
    let new = [
        ("same", t("And so my fellow Americans.", 0.99)),
        ("punct", t("and so, my fellow Americans", 0.99)),
        (
            "one_word",
            t("ask not what your country can do four you", 0.99),
        ),
        ("other", t("something entirely different here", 0.99)),
        ("added", t("x", 0.99)),
    ];
    let o: Vec<(&str, &str)> = old.iter().map(|(a, b)| (*a, b.as_str())).collect();
    let n: Vec<(&str, &str)> = new.iter().map(|(a, b)| (*a, b.as_str())).collect();
    goldens(d.path(), "1.0.0", "macos-arm64", true, &o);
    goldens(d.path(), "1.1.0", "macos-arm64", false, &n);
    let r = drift(d.path());
    assert!(r.status.success(), "{}", err(&r));
    let report = out(&r);
    assert!(row(&report, "macos-arm64", "same").contains("| exact |"));
    assert!(row(&report, "macos-arm64", "punct").contains("| same-words |"));
    assert!(
        row(&report, "macos-arm64", "one_word").contains("| wer:0.15 |")
            || row(&report, "macos-arm64", "one_word").contains("| wer:0.25 |")
    );
    assert!(row(&report, "macos-arm64", "other").contains("beyond"));
    assert!(row(&report, "macos-arm64", "gone").contains("removed"));
    assert!(row(&report, "macos-arm64", "added").contains("added"));
    assert!(report.contains("Signed off: (pending)"));
}

#[test]
fn a_language_probability_move_beyond_the_tolerance_is_beyond_every_class() {
    let d = tempfile::tempdir().unwrap();
    goldens(
        d.path(),
        "1.0.0",
        "macos-arm64",
        true,
        &[("c", &t("hello world", 0.99))],
    );
    goldens(
        d.path(),
        "1.1.0",
        "macos-arm64",
        false,
        &[("c", &t("hello world", 0.50))],
    );
    let report = out(&drift(d.path()));
    let r = row(&report, "macos-arm64", "c");
    assert!(
        r.contains("beyond") && r.contains("language_probability"),
        "{r}"
    );
}

#[test]
fn an_identical_core_reports_no_drift() {
    let d = tempfile::tempdir().unwrap();
    for v in ["1.0.0", "1.1.0"] {
        goldens(
            d.path(),
            v,
            "macos-arm64",
            v == "1.0.0",
            &[("c", &t("hello world", 0.99))],
        );
    }
    assert!(out(&drift(d.path())).contains("No Transcript changed"));
}

#[test]
fn it_writes_the_report_to_a_file() {
    let d = tempfile::tempdir().unwrap();
    for v in ["1.0.0", "1.1.0"] {
        goldens(
            d.path(),
            v,
            "macos-arm64",
            v == "1.0.0",
            &[("c", &t("hello world", 0.99))],
        );
    }
    let f = d.path().join("report.md");
    let o = xtask(&[
        "release",
        "drift",
        "--goldens-root",
        d.path().to_str().unwrap(),
        "--previous",
        "1.0.0",
        "--new",
        "1.1.0",
        "--out",
        f.to_str().unwrap(),
    ]);
    assert!(o.status.success());
    assert!(std::fs::read_to_string(f)
        .unwrap()
        .starts_with("# Drift report: core 1.0.0 to 1.1.0"));
}
