//! The built-in formats: WAV PCM, MP3, FLAC and OGG/Vorbis, by Symphonia.
use super::resample::Streamed;
use super::Decoded;
use crate::error::Error;
use crate::run::Poller;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    DecoderOptions, CODEC_TYPE_FLAC, CODEC_TYPE_MP3, CODEC_TYPE_NULL, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymErr;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// How many leading bytes the content check reads (and the WAV chunk walk below).
pub const HEAD_LEN: usize = 4096;

pub enum Outcome {
    Decoded(Decoded),
    /// Not a built-in format (or a built-in container with a codec this build lacks): the
    /// External decoder's turn. The text says why, for the message.
    NotBuiltIn(String),
}

/// Whether the first bytes are a built-in format's magic *at offset 0*. Symphonia's probe
/// scans forward for a marker, so on its own it "recognises" an MP3 sync word deep inside
/// junk or inside an M4A; this check comes first (an upstream gap, docs/upstream.md).
fn has_built_in_magic(head: &[u8]) -> bool {
    head.starts_with(b"fLaC")
        || head.starts_with(b"OggS")
        || head.starts_with(b"ID3")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE"))
        // An MPEG audio frame header: 11 sync bits, a version other than the reserved one and
        // a layer other than 00 (which an ADTS/AAC stream has).
        || matches!(head, [0xFF, b1, ..] if b1 & 0xE0 == 0xE0 && b1 & 0x18 != 0x08 && b1 & 0x06 != 0)
}

/// A WAV streamed out of an encoder cannot know its length, so its RIFF and `data` sizes are
/// 0xFFFFFFFF ("unknown"). Symphonia takes them literally (an empty stream, or a frame
/// count that is never met), so such a file is presented with the sizes the bytes actually
/// have, and its length is then not checked against a declaration that was never one.
struct WavSizes {
    /// `(offset of a 4-byte size field, the value to present)`.
    patches: Vec<(u64, u32)>,
    /// Whether the `data` size was one of the two sentinels.
    unknown_length: bool,
}

fn wav_sizes(head: &[u8], byte_len: Option<u64>) -> Option<WavSizes> {
    if !(head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE")) {
        return None;
    }
    let byte_len = byte_len?;
    // Only 0xFFFFFFFF means "unknown": a 0 is a plain, empty data chunk, and whatever follows
    // it (a LIST, say) is not audio.
    let unknown = |v: u32| v == u32::MAX;
    let le = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().expect("4 bytes"));
    let mut patches = Vec::new();
    if unknown(le(4)) {
        patches.push((
            4,
            byte_len.saturating_sub(8).min(u64::from(u32::MAX)) as u32,
        ));
    }
    let mut at = 12usize;
    while at + 8 <= head.len() {
        let size = le(at + 4);
        if &head[at..at + 4] == b"data" {
            if !unknown(size) {
                break;
            }
            let rest = byte_len
                .saturating_sub(at as u64 + 8)
                .min(u64::from(u32::MAX)) as u32;
            patches.push((at as u64 + 4, rest));
            return Some(WavSizes {
                patches,
                unknown_length: true,
            });
        }
        at += 8 + size as usize + (size as usize & 1);
    }
    None
}

struct PatchedSizes {
    inner: Box<dyn MediaSource>,
    patches: Vec<(u64, u32)>,
}

impl std::io::Read for PatchedSizes {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let start = std::io::Seek::stream_position(&mut self.inner)?;
        let n = self.inner.read(buf)?;
        for (at, value) in &self.patches {
            for (i, byte) in value.to_le_bytes().iter().enumerate() {
                let p = at + i as u64;
                if p >= start && p < start + n as u64 {
                    buf[(p - start) as usize] = *byte;
                }
            }
        }
        Ok(n)
    }
}

impl std::io::Seek for PatchedSizes {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

impl MediaSource for PatchedSizes {
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable()
    }
    fn byte_len(&self) -> Option<u64> {
        self.inner.byte_len()
    }
}

fn decoder_name(codec: symphonia::core::codecs::CodecType) -> &'static str {
    match codec {
        CODEC_TYPE_MP3 => "mp3",
        CODEC_TYPE_FLAC => "flac",
        CODEC_TYPE_VORBIS => "ogg",
        _ => "wav",
    }
}

fn corrupt(e: impl std::fmt::Display) -> Error {
    Error::new("audio_corrupt", e.to_string())
}

/// What a stream decoded to, at the source rate, one mono chunk at a time.
struct Stream {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track_id: u32,
    rate: Option<u32>,
    declared_frames: Option<u64>,
    codec: symphonia::core::codecs::CodecType,
}

/// The sample rate in a WAV's `fmt ` chunk, when it lies in `head`.
fn wav_rate(head: &[u8]) -> Option<u32> {
    if !(head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE")) {
        return None;
    }
    let mut at = 12usize;
    while at + 8 <= head.len() {
        let size = u32::from_le_bytes(head[at + 4..at + 8].try_into().ok()?) as usize;
        if &head[at..at + 4] == b"fmt " {
            let r = head.get(at + 12..at + 16)?;
            return Some(u32::from_le_bytes(r.try_into().ok()?));
        }
        at += 8 + size + (size & 1);
    }
    None
}

/// The last Ogg page of a stream carries the end-of-stream flag; a file cut anywhere else does
/// not end on one. (Symphonia reports a cut Ogg file as a clean end: docs/upstream.md.) `true`
/// when the file is seekable and its last page is *not* flagged. The source is left at 0.
fn ogg_cut_short(source: &mut dyn MediaSource) -> bool {
    use std::io::{Read, SeekFrom};
    let Some(len) = source.byte_len() else {
        return false;
    };
    // A page is at most 65 307 bytes.
    let from = len.saturating_sub(65_307 + 4);
    let mut tail = Vec::new();
    let read = source
        .seek(SeekFrom::Start(from))
        .and_then(|_| Read::read_to_end(&mut *source, &mut tail));
    let _ = source.seek(SeekFrom::Start(0));
    if read.is_err() {
        return false;
    }
    // The last page must be whole and carry the end-of-stream flag (bit 2 of its header type).
    let Some(i) = tail.windows(4).rposition(|w| w == b"OggS") else {
        return true;
    };
    let page = &tail[i..];
    let (Some(flags), Some(&segments)) = (page.get(5), page.get(26)) else {
        return true;
    };
    let table = 27 + usize::from(segments);
    let Some(lacing) = page.get(27..table) else {
        return true;
    };
    let whole = table + lacing.iter().map(|&b| usize::from(b)).sum::<usize>();
    page.len() < whole || flags & 0x04 == 0
}

fn open(mut source: Box<dyn MediaSource>, head: &[u8]) -> Result<Result<Stream, String>, Error> {
    if !has_built_in_magic(head) {
        return Ok(Err("not a recognised audio format".into()));
    }
    // Symphonia panics on a rate of 0, and a rate outside the bounds is refused before any
    // decoding: this is the earliest place the WAV header says so.
    if let Some(r) = wav_rate(head) {
        if !(super::resample::MIN_RATE..=super::resample::MAX_RATE).contains(&r) {
            return Err(Error::new(
                "audio_unsupported",
                format!("sample rate {r} Hz is outside the supported range"),
            ));
        }
    }
    let ogg_truncated = head.starts_with(b"OggS") && ogg_cut_short(source.as_mut());
    let sizes = wav_sizes(head, source.byte_len());
    let source: Box<dyn MediaSource> = match &sizes {
        Some(w) => Box::new(PatchedSizes {
            inner: source,
            patches: w.patches.clone(),
        }),
        None => source,
    };
    let mss = MediaSourceStream::new(source, Default::default());
    // No extension hint: content only. Gapless is off by default in Symphonia; the spec
    // wants encoder delay and padding trimmed (#19 Q4).
    let probed = symphonia::default::get_probe().format(
        &Hint::new(),
        mss,
        &FormatOptions {
            enable_gapless: true,
            ..Default::default()
        },
        &MetadataOptions::default(),
    );
    let probed = match probed {
        Ok(p) => p,
        // An ID3 tag is in front of MP3 and also of AAC (ADTS) and others: when no built-in
        // format is found behind it, the file is not one of ours.
        Err(e) if head.starts_with(b"ID3") => return Ok(Err(e.to_string())),
        Err(SymErr::Unsupported(m)) => return Ok(Err(m.to_string())),
        Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(corrupt("the file ends before its audio starts"))
        }
        Err(e) => return Err(corrupt(e)),
    };
    let format = probed.format;
    let Some(track) = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
    else {
        return Ok(Err("no audio track".into()));
    };
    let decoder = match symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
    {
        Ok(d) => d,
        Err(SymErr::Unsupported(m)) => return Ok(Err(m.to_string())),
        Err(e) => return Err(corrupt(e)),
    };
    // Only now is the container known to be one this build decodes (an Opus file is not, and
    // belongs to the External decoder whole, cut or not).
    if ogg_truncated {
        return Err(corrupt("the Ogg stream ends before its last page"));
    }
    Ok(Ok(Stream {
        track_id: track.id,
        rate: track.codec_params.sample_rate,
        declared_frames: track
            .codec_params
            .n_frames
            .filter(|_| !sizes.as_ref().is_some_and(|w| w.unknown_length)),
        codec: track.codec_params.codec,
        format,
        decoder,
    }))
}

impl Stream {
    /// Run the stream to its end, handing each decoded packet, mixed down to mono (the mean of
    /// the channels), to `sink` with the source rate. Returns the frames delivered.
    fn run(
        &mut self,
        poller: Option<&Poller>,
        mut sink: impl FnMut(u32, &[f32]) -> Result<(), Error>,
    ) -> Result<u64, Error> {
        let mut buffer: Option<SampleBuffer<f32>> = None;
        let mut mono: Vec<f32> = Vec::new();
        let mut frames = 0u64;
        let mut rate = self.rate;
        loop {
            if let Some(p) = poller {
                p.check()?;
            }
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(corrupt(e)),
            };
            if packet.track_id() != self.track_id {
                continue;
            }
            let decoded = self.decoder.decode(&packet).map_err(corrupt)?;
            let spec = *decoded.spec();
            match rate {
                Some(r) if r != spec.rate => {
                    return Err(corrupt(format!(
                        "the sample rate changes from {r} to {}",
                        spec.rate
                    )))
                }
                _ => rate = Some(spec.rate),
            }
            let channels = spec.channels.count();
            if channels == 0 {
                return Err(corrupt("a packet without channels"));
            }
            if buffer
                .as_ref()
                .is_none_or(|b| b.capacity() < decoded.capacity() * channels)
            {
                buffer = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
            }
            let b = buffer.as_mut().expect("just set");
            b.copy_interleaved_ref(decoded);
            mono.clear();
            mono.extend(
                b.samples()
                    .chunks(channels)
                    .map(|f| f.iter().sum::<f32>() / channels as f32),
            );
            // A float WAV can hold NaN or infinity, and the sum of finite channels can overflow.
            if mono.iter().any(|s| !s.is_finite()) {
                return Err(corrupt(
                    "the audio holds a sample that is not a finite number",
                ));
            }
            frames += mono.len() as u64;
            sink(spec.rate, &mono)?;
        }
        // A file that ends before the length it declares (the data chunk of a WAV, the
        // STREAMINFO of a FLAC, the frame count of an MP3's Xing/Info tag) is truncated.
        if let Some(declared) = self.declared_frames {
            if frames < declared {
                return Err(corrupt(format!(
                    "the file ends after {frames} of the {declared} frames it declares"
                )));
            }
        }
        Ok(frames)
    }
}

/// A panic inside the decoder (Symphonia has some on hostile input) is a corrupt file, never a
/// crash of the host.
fn guarded<T>(f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err(corrupt("the decoder failed on this file")))
}

pub fn decode(
    source: Box<dyn MediaSource>,
    head: &[u8],
    poller: &Poller,
) -> Result<Outcome, Error> {
    guarded(|| decode_inner(source, head, poller))
}

fn decode_inner(
    source: Box<dyn MediaSource>,
    head: &[u8],
    poller: &Poller,
) -> Result<Outcome, Error> {
    let mut stream = match open(source, head)? {
        Ok(s) => s,
        Err(why) => return Ok(Outcome::NotBuiltIn(why)),
    };
    let decoder = decoder_name(stream.codec);
    let mut resampler: Option<Streamed> = None;
    stream.run(Some(poller), |rate, mono| {
        if resampler.is_none() {
            resampler = Some(Streamed::new(rate)?);
        }
        resampler.as_mut().expect("just set").push(mono)
    })?;
    let samples = match resampler {
        Some(r) => r.finish()?,
        // No packet at all: zero-length audio.
        None => Vec::new(),
    };
    Ok(Outcome::Decoded(Decoded { samples, decoder }))
}

pub fn decode_source_rate(bytes: &[u8]) -> Result<(Vec<f32>, u32), Error> {
    guarded(|| decode_source_rate_inner(bytes))
}

fn decode_source_rate_inner(bytes: &[u8]) -> Result<(Vec<f32>, u32), Error> {
    let head = &bytes[..bytes.len().min(HEAD_LEN)];
    let mut stream = match open(Box::new(std::io::Cursor::new(bytes.to_vec())), head)? {
        Ok(s) => s,
        Err(why) => return Err(Error::new("audio_unsupported", why)),
    };
    let mut all = Vec::new();
    let mut rate = stream.rate.unwrap_or(0);
    stream.run(None, |r, mono| {
        rate = r;
        all.extend_from_slice(mono);
        Ok(())
    })?;
    Ok((all, rate))
}
