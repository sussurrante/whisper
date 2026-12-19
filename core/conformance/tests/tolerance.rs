//! Tolerance classes as #12 Q12 defines them.
use conformance::tolerance::{invariants, like, Class};
use serde_json::{json, Value};

fn t(text: &str, lang: &str, prob: Value, dur: u64) -> Value {
    json!({"text": text, "language": lang, "language_probability": prob,
           "duration_ms": dur, "segments": [{"start_ms": 0, "end_ms": dur, "text": text}]})
}

fn class(s: &str) -> Class {
    Class::parse(s).unwrap()
}

#[test]
fn classes_parse() {
    assert_eq!(Class::parse("exact"), Ok(Class::Exact));
    assert_eq!(Class::parse("same-words"), Ok(Class::SameWords));
    assert_eq!(Class::parse("wer:0.02"), Ok(Class::Wer(0.02)));
    assert!(Class::parse("wer:").is_err());
    // Exactly the case schema's pattern: wer:[0-9]+(\.[0-9]+)?
    for bad in [
        "wer:1.",
        "wer:.5",
        "wer:1e-2",
        "wer:+1",
        "wer:-1",
        "wer:inf",
        "wer:NaN",
        "wer: 1",
        "wer:1.5.2",
    ] {
        assert!(Class::parse(bad).is_err(), "{bad}");
    }
    assert_eq!(Class::parse("wer:1"), Ok(Class::Wer(1.0)));
    assert!(Class::parse("fuzzy").is_err());
}

#[test]
fn same_words_ignores_case_punctuation_and_whitespace() {
    let a = t(
        "Ask not what your country can do for you.",
        "en",
        json!(0.98),
        11000,
    );
    let b = t(
        "ask not,  what your country can do for you",
        "en",
        json!(0.97),
        11050,
    );
    assert_eq!(like(&a, &b, &class("same-words")), Ok(()));
}

#[test]
fn same_words_applies_nfkc_and_treats_spaced_and_unspaced_scripts_alike() {
    let a = t("ＡＢＣ 你好 世界", "zh", json!(null), 1000);
    let b = t("abc你好世界。", "zh", json!(null), 1000);
    assert_eq!(like(&a, &b, &class("same-words")), Ok(()));
}

#[test]
fn same_words_fails_on_a_different_word() {
    let a = t("ask not what", "en", json!(0.9), 1000);
    let b = t("ask now what", "en", json!(0.9), 1000);
    assert!(like(&a, &b, &class("same-words")).is_err());
}

#[test]
fn same_words_fails_on_language_probability_duration_or_language() {
    let a = t("hi", "en", json!(0.90), 1000);
    assert!(like(&a, &t("hi", "en", json!(0.93), 1000), &class("same-words")).is_err());
    assert!(like(&a, &t("hi", "en", json!(null), 1000), &class("same-words")).is_err());
    assert!(like(&a, &t("hi", "en", json!(0.90), 1101), &class("same-words")).is_err());
    assert!(like(&a, &t("hi", "de", json!(0.90), 1000), &class("same-words")).is_err());
    assert_eq!(
        like(&a, &t("hi", "en", json!(0.91), 1100), &class("same-words")),
        Ok(())
    );
}

#[test]
fn same_words_checks_segments_against_the_invariants_only() {
    let a = t("hi", "en", json!(0.9), 1000);
    let mut b = a.clone();
    b["segments"] = json!([{"start_ms": 0, "end_ms": 400, "text": "h"}, {"start_ms": 400, "end_ms": 900, "text": "i"}]);
    assert_eq!(like(&a, &b, &class("same-words")), Ok(()));
    b["segments"] = json!([{"start_ms": 0, "end_ms": 1500, "text": "hi"}]);
    assert!(like(&a, &b, &class("same-words")).is_err());
}

#[test]
fn wer_allows_word_errors_up_to_the_bound() {
    let a = t(
        "one two three four five six seven eight nine ten",
        "en",
        json!(0.9),
        1000,
    );
    let b = t(
        "one two three four five six seven eight nine tin",
        "en",
        json!(0.9),
        1000,
    );
    assert_eq!(like(&a, &b, &class("wer:0.10")), Ok(()));
    assert!(like(&a, &b, &class("wer:0.05")).is_err());
}

#[test]
fn wer_keeps_whitespace_as_word_boundaries_and_uses_cer_for_cjk() {
    let a = t("the cat sat", "en", json!(0.9), 1000);
    let b = t("thecat sat", "en", json!(0.9), 1000);
    // "the cat" -> "thecat": one substitution + one deletion over 3 words.
    assert!(like(&a, &b, &class("wer:0.30")).is_err());
    assert_eq!(like(&a, &b, &class("wer:0.70")), Ok(()));
    let a = t("今日は天気がいい", "ja", json!(null), 1000);
    let b = t("今日は天気がよい", "ja", json!(null), 1000);
    // CER: 1 of 8 characters.
    assert_eq!(like(&a, &b, &class("wer:0.13")), Ok(()));
    assert!(like(&a, &b, &class("wer:0.10")).is_err());
}

#[test]
fn exact_class_is_the_exact_comparison() {
    let a = t("hi", "en", json!(1e-5), 1000);
    let mut b = a.clone();
    b["language_probability"] = json!(1.0e-5);
    assert_eq!(like(&a, &b, &Class::Exact), Ok(()));
    b["text"] = json!("Hi");
    assert!(like(&a, &b, &Class::Exact).is_err());
}

#[test]
fn invariants_hold_or_name_the_violation() {
    assert_eq!(invariants(&t("hi", "en", json!(0.9), 1000)), Ok(()));
    let mut bad = t("hi", "en", json!(0.9), 1000);
    bad["segments"] = json!([{"start_ms": 600, "end_ms": 700, "text": "a"}, {"start_ms": 100, "end_ms": 200, "text": "b"}]);
    assert!(invariants(&bad).unwrap_err().contains("ordered"));
    bad["segments"] = json!([{"start_ms": 700, "end_ms": 600, "text": "a"}]);
    assert!(invariants(&bad).is_err());
}
