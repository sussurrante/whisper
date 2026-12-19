//! Every conformance-tested category of the audio group has a case that expects it (#35).
use conformance::judge::load_cases;
use serde_json::Value;
use std::path::Path;

#[test]
fn every_audio_group_category_has_a_conformance_case() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec");
    let errors: Value =
        serde_json::from_str(&std::fs::read_to_string(spec.join("errors.json")).unwrap()).unwrap();
    let audio: Vec<&str> = errors["categories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["group"] == "audio" && c["test"] == "conformance")
        .map(|c| c["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        audio,
        [
            "audio_unreadable",
            "audio_unsupported",
            "audio_corrupt",
            "decoder_failed"
        ]
    );
    let cases = load_cases(&spec.join("conformance/cases")).unwrap();
    for code in audio {
        let n = cases
            .iter()
            .filter(|c| c.expect.as_ref().is_some_and(|e| e["error"] == code))
            .count();
        assert!(n >= 1, "no conformance case expects {code}");
    }
}
