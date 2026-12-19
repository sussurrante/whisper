//! The samples-input rule: a samples case hands the core the data of its fixture WAV.
use conformance::samples::from_wav;

fn wav(
    extra_chunk: bool,
    format: u16,
    channels: u16,
    rate: u32,
    bits: u16,
    data: &[u8],
) -> Vec<u8> {
    let mut b = b"RIFF\0\0\0\0WAVE".to_vec();
    b.extend(b"fmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(format.to_le_bytes());
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * u32::from(channels) * u32::from(bits) / 8).to_le_bytes());
    b.extend((channels * bits / 8).to_le_bytes());
    b.extend(bits.to_le_bytes());
    if extra_chunk {
        b.extend(b"LIST");
        b.extend(5u32.to_le_bytes());
        b.extend(b"abcde\0"); // odd size: padded to even
    }
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    b
}

#[test]
fn s16_is_divided_by_32768_exactly() {
    let data: Vec<u8> = [0i16, 1, -1, 32767, -32768]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    let s = from_wav(&wav(false, 1, 1, 16000, 16, &data)).unwrap();
    assert_eq!(
        s,
        [0.0, 1.0 / 32768.0, -1.0 / 32768.0, 32767.0 / 32768.0, -1.0]
    );
}

#[test]
fn chunks_before_data_are_skipped_including_their_padding() {
    let s = from_wav(&wav(true, 1, 1, 16000, 16, &[0, 64])).unwrap();
    assert_eq!(s, [0.5]);
}

#[test]
fn only_16_khz_mono_s16_pcm_is_a_samples_fixture() {
    for (f, c, r, b) in [
        (3, 1, 16000, 32),
        (1, 2, 16000, 16),
        (1, 1, 44100, 16),
        (1, 1, 16000, 8),
    ] {
        assert!(
            from_wav(&wav(false, f, c, r, b, &[0; 8])).is_err(),
            "{f} {c} {r} {b}"
        );
    }
    assert!(from_wav(b"not a wav").is_err());
}
