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

#[test]
fn the_tone_wavs_have_their_source_rates_and_channels() {
    let all = generate();
    let header = |name: &str| {
        let (_, b) = all.iter().find(|(n, _)| n == name).unwrap();
        (
            u16::from_le_bytes(b[22..24].try_into().unwrap()),
            u32::from_le_bytes(b[24..28].try_into().unwrap()),
            (b.len() - 44) / 2,
        )
    };
    assert_eq!(header("tone_44k_stereo.wav"), (2, 44100, 44100 * 3 * 2));
    assert_eq!(header("tone_48k_mono.wav"), (1, 48000, 48000 * 3));
}

#[test]
fn the_encoded_fixtures_are_what_the_pinned_ffmpeg_makes() {
    let version = std::process::Command::new("ffmpeg")
        .arg("-version")
        .output();
    let first = version
        .as_ref()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_string)
        })
        .unwrap_or_default();
    // The encoders' bytes depend on the CPU architecture as well as on the build: the committed
    // fixtures were encoded on x86-64, and the same package on arm64 writes other bytes (#38).
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipped: the committed encoded fixtures were made on x86-64");
        return;
    }
    if !first.starts_with("ffmpeg version 6.1.1-3ubuntu5") {
        // Another build may encode other bytes; the committed ones stay the reference. CI pins
        // the build, so there a different one is a failure, not a skip.
        assert!(
            std::env::var_os("CI").is_none(),
            "CI must have ffmpeg 6.1.1-3ubuntu5, found {first:?}"
        );
        eprintln!("skipped: pinned ffmpeg (6.1.1-3ubuntu5) not installed ({first:?})");
        return;
    }
    let o = std::process::Command::new(dir().join("encode-fixtures.sh"))
        .arg("--verify")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}
