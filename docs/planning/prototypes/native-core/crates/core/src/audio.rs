//! Content-sniffed decode (Symphonia) + mixdown + resample to 16 kHz mono f32 (rubato).
use crate::Error;
use rubato::{FftFixedIn, Resampler};
use std::io::Cursor;
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymErr;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

const TARGET_RATE: usize = 16_000;

pub fn decode_path(p: &Path) -> Result<Vec<f32>, Error> {
    let f = std::fs::File::open(p).map_err(|e| Error::new("audio_unreadable", format!("{}: {e}", p.display())))?;
    decode(Box::new(f))
}

pub fn decode_buffer(b: &[u8]) -> Result<Vec<f32>, Error> {
    decode(Box::new(Cursor::new(b.to_vec())))
}

fn decode(src: Box<dyn MediaSource>) -> Result<Vec<f32>, Error> {
    let mss = MediaSourceStream::new(src, Default::default());
    let probed = symphonia::default::get_probe()
        .format(&Hint::new(), mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| Error::new("audio_unsupported", e.to_string()))?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| Error::new("audio_unsupported", "no audio track"))?;
    let track_id = track.id;
    let mut dec = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| Error::new("audio_unsupported", e.to_string()))?;

    let mut mono = Vec::new();
    let mut rate = 0usize;
    let mut sb: Option<SampleBuffer<f32>> = None;
    loop {
        let pkt = match format.next_packet() {
            Ok(p) => p,
            Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymErr::ResetRequired) => break,
            Err(e) => return Err(Error::new("audio_corrupt", e.to_string())),
        };
        if pkt.track_id() != track_id {
            continue;
        }
        let buf = match dec.decode(&pkt) {
            Ok(b) => b,
            Err(SymErr::DecodeError(_)) => continue,
            Err(e) => return Err(Error::new("audio_corrupt", e.to_string())),
        };
        let spec = *buf.spec();
        rate = spec.rate as usize;
        let ch = spec.channels.count();
        if sb.as_ref().map_or(true, |s| s.capacity() < buf.capacity() * ch) {
            sb = Some(SampleBuffer::<f32>::new(buf.capacity() as u64, spec));
        }
        let s = sb.as_mut().unwrap();
        s.copy_interleaved_ref(buf);
        for frame in s.samples().chunks(ch) {
            mono.push(frame.iter().sum::<f32>() / ch as f32);
        }
    }
    if rate == 0 {
        return Err(Error::new("audio_corrupt", "no decodable audio"));
    }
    resample(mono, rate)
}

fn resample(mono: Vec<f32>, from: usize) -> Result<Vec<f32>, Error> {
    if from == TARGET_RATE {
        return Ok(mono);
    }
    let err = |e: &dyn std::fmt::Display| Error::new("audio_corrupt", format!("resample: {e}"));
    let mut r = FftFixedIn::<f32>::new(from, TARGET_RATE, 1024, 2, 1).map_err(|e| err(&e))?;
    let delay = r.output_delay();
    let expected = mono.len() * TARGET_RATE / from;
    let mut out = Vec::with_capacity(expected + delay + 4096);
    let mut pos = 0;
    while mono.len() - pos >= r.input_frames_next() {
        let n = r.input_frames_next();
        let o = r.process(&[&mono[pos..pos + n]], None).map_err(|e| err(&e))?;
        out.extend_from_slice(&o[0]);
        pos += n;
    }
    if pos < mono.len() {
        let o = r.process_partial(Some(&[&mono[pos..]]), None).map_err(|e| err(&e))?;
        out.extend_from_slice(&o[0]);
    }
    while out.len() < expected + delay {
        let o = r.process_partial::<&[f32]>(None, None).map_err(|e| err(&e))?;
        if o[0].is_empty() {
            break;
        }
        out.extend_from_slice(&o[0]);
    }
    out.drain(..delay.min(out.len()));
    out.truncate(expected);
    Ok(out)
}
