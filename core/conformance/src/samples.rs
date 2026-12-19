//! The samples-input rule (spec/conformance.md): a case with `input.kind: samples` names a
//! fixture WAV, and the package hands the core that WAV's *data*, already decoded: each
//! 16-bit little-endian sample `s` as the `f32` `s / 32768.0`. Only 16 kHz mono s16 PCM WAVs
//! qualify, so the samples are exactly what the core's own WAV decoder produces.

/// The samples of a 16 kHz mono signed 16-bit PCM WAV.
pub fn from_wav(b: &[u8]) -> Result<Vec<f32>, String> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let le16 = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
    let le32 = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let mut at = 12;
    let mut format_ok = false;
    while at + 8 <= b.len() {
        let size = le32(at + 4) as usize;
        let body = at + 8;
        match &b[at..at + 4] {
            b"fmt " => {
                if size < 16 || body + 16 > b.len() {
                    return Err("short fmt chunk".into());
                }
                format_ok = le16(body) == 1
                    && le16(body + 2) == 1
                    && le32(body + 4) == 16_000
                    && le16(body + 14) == 16;
            }
            b"data" => {
                if !format_ok {
                    return Err("a samples fixture must be 16 kHz mono signed 16-bit PCM".into());
                }
                let end = body.checked_add(size).filter(|e| *e <= b.len());
                let end = end.ok_or("the data chunk runs past the end of the file")?;
                return Ok(b[body..end]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0)
                    .collect());
            }
            _ => {}
        }
        at = body + size + (size & 1);
    }
    Err("no data chunk".into())
}
