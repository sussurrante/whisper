//! The error categories are the specification's: `spec/errors.json` is the list.
use sussurrante_whisper::{Error, ErrorCategory, ErrorGroup};

fn spec_codes() -> Vec<String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../spec/errors.json");
    let spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    spec["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["code"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn every_category_of_the_specification_has_a_name_that_round_trips() {
    let codes = spec_codes();
    assert_eq!(codes.len(), 26);
    for code in codes {
        let category =
            ErrorCategory::from_code(&code).unwrap_or_else(|| panic!("no category for {code}"));
        assert_eq!(category.code(), code);
    }
}

#[test]
fn a_name_the_specification_does_not_list_is_no_category() {
    assert_eq!(ErrorCategory::from_code("made_up"), None);
}

#[test]
fn an_error_names_its_category_and_displays_the_wire_name() {
    let e = Error::new(ErrorCategory::Timeout, "the timeout expired");
    assert_eq!(e.category(), ErrorCategory::Timeout);
    assert_eq!(e.message(), "the timeout expired");
    assert_eq!(e.to_string(), "timeout: the timeout expired");
}

#[test]
fn the_types_a_caller_shares_across_threads_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync + 'static>() {}
    assert_send_sync::<Error>();
    assert_send_sync::<sussurrante_whisper::Whisper>();
    assert_send_sync::<sussurrante_whisper::Model>();
    assert_send_sync::<sussurrante_whisper::Transcript>();
    assert_send_sync::<sussurrante_whisper::Options>();
    fn assert_error<T: std::error::Error>() {}
    assert_error::<Error>();
}

#[test]
fn every_category_is_in_the_group_the_specification_gives_it() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../spec/errors.json");
    let spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for c in spec["categories"].as_array().unwrap() {
        let code = c["code"].as_str().unwrap();
        let category = ErrorCategory::from_code(code).unwrap();
        assert_eq!(
            category.group().code(),
            c["group"].as_str().unwrap(),
            "{code}"
        );
    }
    // The six groups of the specification, by name.
    let groups: Vec<&str> = spec["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["id"].as_str().unwrap())
        .collect();
    assert_eq!(groups.len(), 6);
    for g in groups {
        assert!(ErrorGroup::from_code(g).is_some(), "{g}");
    }
}

#[test]
fn an_error_knows_its_group() {
    let e = Error::new(ErrorCategory::Offline, "no network");
    assert_eq!(e.group(), ErrorGroup::ModelManagement);
}
