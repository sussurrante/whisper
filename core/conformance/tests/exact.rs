//! Exact comparison: parsed JSON values, key order, string bytes, numbers as f64.
use conformance::exact::equal;
use serde_json::Value;

fn j(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

const T: &str = r#"{"text":"Ask not","language":"en","language_probability":0.98,"duration_ms":11000,"segments":[{"start_ms":0,"end_ms":3000,"text":"Ask not"}]}"#;

#[test]
fn identical_documents_are_equal() {
    assert_eq!(equal(&j(T), &j(T)), Ok(()));
}

#[test]
fn a_swapped_key_order_fails() {
    let swapped = r#"{"language":"en","text":"Ask not","language_probability":0.98,"duration_ms":11000,"segments":[{"start_ms":0,"end_ms":3000,"text":"Ask not"}]}"#;
    let e = equal(&j(T), &j(swapped)).unwrap_err();
    assert!(e.contains("key order"), "{e}");
}

#[test]
fn a_swapped_key_order_inside_a_segment_fails() {
    let swapped = T.replace(
        r#"{"start_ms":0,"end_ms":3000"#,
        r#"{"end_ms":3000,"start_ms":0"#,
    );
    assert!(equal(&j(T), &j(&swapped)).is_err());
}

#[test]
fn an_altered_string_fails() {
    let e = equal(&j(T), &j(&T.replace("Ask not", "Ask Not"))).unwrap_err();
    assert!(e.contains("text"), "{e}");
}

#[test]
fn strings_compare_by_bytes_not_by_unicode_equivalence() {
    // "é" precomposed vs "e" + combining acute: equal after NFC, different bytes.
    assert!(equal(&j(r#"{"t":"\u00e9"}"#), &j(r#"{"t":"e\u0301"}"#)).is_err());
}

#[test]
fn an_altered_number_fails() {
    let e = equal(&j(T), &j(&T.replace("\"end_ms\":3000", "\"end_ms\":3010"))).unwrap_err();
    assert!(e.contains("end_ms"), "{e}");
}

#[test]
fn float_formatting_does_not_matter() {
    assert_eq!(equal(&j(r#"{"p":1e-5}"#), &j(r#"{"p":1.0e-5}"#)), Ok(()));
    assert_eq!(equal(&j(r#"{"p":0.00001}"#), &j(r#"{"p":1E-5}"#)), Ok(()));
    assert_eq!(equal(&j(r#"{"d":11000}"#), &j(r#"{"d":11000.0}"#)), Ok(()));
}

#[test]
fn null_is_not_zero_and_a_missing_key_fails() {
    assert!(equal(&j(r#"{"p":null}"#), &j(r#"{"p":0}"#)).is_err());
    assert!(equal(&j(r#"{"a":1,"b":2}"#), &j(r#"{"a":1}"#)).is_err());
    assert!(equal(&j(r#"{"a":1}"#), &j(r#"{"a":1,"b":2}"#)).is_err());
}

#[test]
fn arrays_compare_in_order_and_by_length() {
    assert!(equal(&j("[1,2]"), &j("[2,1]")).is_err());
    assert!(equal(&j("[1,2]"), &j("[1,2,3]")).is_err());
}

#[test]
fn numbers_compare_as_f64_so_big_integers_and_negative_zero_collapse() {
    // Documented in spec/conformance.md: above 2^53 distinct integers compare equal, and -0 equals 0.
    assert_eq!(
        equal(
            &j(r#"{"n":9007199254740992}"#),
            &j(r#"{"n":9007199254740993}"#)
        ),
        Ok(())
    );
    assert_eq!(equal(&j(r#"{"n":0}"#), &j(r#"{"n":-0}"#)), Ok(()));
    assert_eq!(equal(&j(r#"{"n":0.0}"#), &j(r#"{"n":-0.0}"#)), Ok(()));
}
