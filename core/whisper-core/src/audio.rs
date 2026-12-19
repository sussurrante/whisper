//! Content-sniffed decoding to 16 kHz mono f32. This slice: WAV (PCM) only, already at
//! 16 kHz; the other built-in formats and resampling arrive with the audio ticket.
use crate::error::Error;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymErr;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const SAMPLE_RATE: u32 = 16_000;

pub struct Decoded {
    pub samples: Vec<f32>,
    /// The Diagnostics `decoder` value.
    pub decoder: &'static str,
}

pub fn decode_file(path: &std::path::Path) -> Result<Decoded, Error> {
    if path.is_dir() {
        return Err(Error::new(
            "audio_unreadable",
            format!("{}: is a directory", path.display()),
        ));
    }
    let file = std::fs::File::open(path)
        .map_err(|e| Error::new("audio_unreadable", format!("{}: {e}", path.display())))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    // No extension hint: the format is recognised by content only.
    let probed = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| {
            Error::new(
                "audio_unsupported",
                format!("not a recognised audio format: {e}"),
            )
        })?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| Error::new("audio_unsupported", "no audio track"))?;
    let (track_id, rate) = (track.id, track.codec_params.sample_rate);
    if rate != Some(SAMPLE_RATE) {
        return Err(Error::new(
            "audio_unsupported",
            format!("sample rate {rate:?}: this build reads 16 kHz audio only"),
        ));
    }
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| Error::new("audio_unsupported", e.to_string()))?;

    let mut mono = Vec::new();
    let mut buffer: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymErr::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(Error::new("audio_corrupt", e.to_string())),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = decoder
            .decode(&packet)
            .map_err(|e| Error::new("audio_corrupt", e.to_string()))?;
        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if buffer
            .as_ref()
            .is_none_or(|b| b.capacity() < decoded.capacity() * channels)
        {
            buffer = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }
        let b = buffer.as_mut().expect("just set");
        b.copy_interleaved_ref(decoded);
        for frame in b.samples().chunks(channels) {
            mono.push(frame.iter().sum::<f32>() / channels as f32);
        }
    }
    Ok(Decoded {
        samples: mono,
        decoder: "wav",
    })
}
