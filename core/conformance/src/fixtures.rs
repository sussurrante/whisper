//! Fixtures that are generated rather than recorded: committed, and reproducible byte for
//! byte from this code (`cargo xtask conformance fixtures` writes them, `--check` verifies).
//! Integer arithmetic only, so no platform's libm can change a byte.

/// A 16 kHz mono signed 16-bit PCM WAV.
fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(1u16.to_le_bytes()); // mono
    b.extend(16000u32.to_le_bytes());
    b.extend(32000u32.to_le_bytes()); // byte rate
    b.extend(2u16.to_le_bytes()); // block align
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for s in samples {
        b.extend(s.to_le_bytes());
    }
    b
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
    ];
    files.sort();
    files
}
