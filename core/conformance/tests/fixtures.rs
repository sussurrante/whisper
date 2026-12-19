//! The committed generated fixtures are exactly what the generator makes.
use conformance::fixtures::generate;
use std::path::Path;

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/conformance/fixtures")
}

#[test]
fn generation_is_deterministic() {
    assert_eq!(generate(), generate());
}

#[test]
fn the_wavs_are_16_khz_mono_s16() {
    let all = generate();
    let (_, silence) = all.iter().find(|(n, _)| n == "silence_5s.wav").unwrap();
    assert_eq!(&silence[0..4], b"RIFF");
    assert_eq!(
        u32::from_le_bytes(silence[24..28].try_into().unwrap()),
        16000
    );
    assert_eq!(u16::from_le_bytes(silence[22..24].try_into().unwrap()), 1);
    assert_eq!(u16::from_le_bytes(silence[34..36].try_into().unwrap()), 16);
    assert_eq!(silence.len(), 44 + 5 * 16000 * 2);
    let (_, short) = all.iter().find(|(n, _)| n == "short_50ms.wav").unwrap();
    assert_eq!(short.len(), 44 + 800 * 2);
    let (_, empty) = all.iter().find(|(n, _)| n == "zero_length.wav").unwrap();
    assert_eq!(empty.len(), 44);
}

#[test]
fn the_committed_files_are_the_generated_ones() {
    for (name, bytes) in generate() {
        let on_disk = std::fs::read(dir().join(&name))
            .unwrap_or_else(|e| panic!("{name}: {e}: run `cargo xtask conformance fixtures`"));
        assert!(on_disk == bytes, "{name} differs from the generator");
    }
}
