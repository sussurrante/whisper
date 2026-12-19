//! Fixtures that are generated rather than recorded: committed, and reproducible byte for
//! byte from this code (`cargo xtask conformance fixtures` writes them, `--check` verifies).
//! Integer arithmetic only, so no platform's libm can change a byte.

/// A 16 kHz mono signed 16-bit PCM WAV.
fn wav(samples: &[i16]) -> Vec<u8> {
    wav_with(16000, 1, samples)
}

/// A signed 16-bit PCM WAV with interleaved `samples`.
fn wav_with(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2 * u32::from(channels)).to_le_bytes()); // byte rate
    b.extend((2 * channels).to_le_bytes()); // block align
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for s in samples {
        b.extend(s.to_le_bytes());
    }
    b
}

/// A triangle wave of `period` samples and amplitude `amp`, from integers only.
fn triangle(i: u32, period: u32, amp: i32) -> i32 {
    let p = (i % period) as i32;
    let half = (period / 2) as i32;
    let up = if p < half { p } else { period as i32 - p };
    (up * 2 - half) * amp / half
}

/// `secs` seconds of a piecewise tone at `rate`: every half second the pitch steps, and each
/// channel has its own pitch, so a mixdown or a resampling that goes wrong changes the bytes.
/// Speech-free, so there is nothing to license.
fn tone(rate: u32, channels: u16, secs: u32) -> Vec<i16> {
    let mut out = Vec::new();
    for i in 0..rate * secs {
        let step = i / (rate / 2);
        for c in 0..u32::from(channels) {
            let period = (rate / 441) * (1 + (step + 2 * c) % 5) / 2 + 20 + 7 * c;
            out.push(triangle(i, period, 6000) as i16);
        }
    }
    out
}

/// `(file name, bytes)`, sorted by name.
pub fn generate() -> Vec<(String, Vec<u8>)> {
    // 50 ms of a square wave (period 36 samples, about 444 Hz): shorter than the engine's
    // 100 ms minimum.
    let short: Vec<i16> = (0..800)
        .map(|i| if (i / 18) % 2 == 0 { 8000 } else { -8000 })
        .collect();
    // Bytes that are no audio format: a fixed linear congruential sequence.
    let mut x: u32 = 0x1234_5678;
    let junk: Vec<u8> = (0..4096)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect();
    let mut files = vec![
        ("junk.bin".to_string(), junk),
        ("short_50ms.wav".to_string(), wav(&short)),
        ("silence_5s.wav".to_string(), wav(&vec![0; 5 * 16000])),
        ("zero_length.wav".to_string(), wav(&[])),
        (
            "tone_44k_stereo.wav".to_string(),
            wav_with(44100, 2, &tone(44100, 2, 3)),
        ),
        (
            "tone_48k_mono.wav".to_string(),
            wav_with(48000, 1, &tone(48000, 1, 3)),
        ),
    ];
    files.sort();
    files
}
