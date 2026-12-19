//! Audio input: a file, a buffer or samples in, 16 kHz mono f32 out (ticket #35).
//!
//! Built-in formats (WAV PCM, MP3, FLAC, OGG/Vorbis) are recognised by content, decoded with
//! Symphonia, mixed down by the mean of the channels and resampled with rubato, all
//! **streamed**: only the 16 kHz mono result is ever held whole, and it is byte-identical to
//! what a whole-buffer decode would give (see [`resample`]). Anything else goes to the
//! External decoder, a user-installed ffmpeg that is invoked and never linked. The decode loop
//! (and every read of the External decoder's output) polls the run's [`Poller`], so a Timeout
//! or an abort ends it between chunks.
mod builtin;
mod external;
mod resample;

use crate::error::Error;
use crate::run::Poller;
use std::path::{Path, PathBuf};

pub use resample::CHUNK_FRAMES as RESAMPLER_CHUNK_FRAMES;

/// The engine's sample rate.
pub const SAMPLE_RATE: u32 = 16_000;

/// The External decoder's location, from the run parameter `external_decoder`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ExternalDecoder {
    /// `null` or absent: look for `ffmpeg` on `PATH`.
    #[default]
    Auto,
    /// `false`: never use one.
    Off,
    /// A path to the executable.
    Path(PathBuf),
}

pub struct Decoded {
    /// 16 kHz mono f32.
    pub samples: Vec<f32>,
    /// The Diagnostics `decoder` value.
    pub decoder: &'static str,
}

/// Decode an audio file.
pub fn decode_file(
    path: &Path,
    external: &ExternalDecoder,
    poller: &Poller,
) -> Result<Decoded, Error> {
    if path.is_dir() {
        return Err(Error::new(
            "audio_unreadable",
            format!("{}: is a directory", path.display()),
        ));
    }
    let mut file = std::fs::File::open(path)
        .map_err(|e| Error::new("audio_unreadable", format!("{}: {e}", path.display())))?;
    let mut head = [0u8; builtin::HEAD_LEN];
    let n = read_head(&mut file, &mut head)
        .map_err(|e| Error::new("audio_unreadable", format!("{}: {e}", path.display())))?;
    use std::io::Seek;
    file.rewind()
        .map_err(|e| Error::new("audio_unreadable", format!("{}: {e}", path.display())))?;
    match builtin::decode(Box::new(file), &head[..n], poller)? {
        builtin::Outcome::Decoded(d) => Ok(d),
        builtin::Outcome::NotBuiltIn(why) => external::decode_path(path, external, &why, poller),
    }
}

/// Decode an in-memory buffer holding an audio file.
pub fn decode_bytes(
    bytes: &[u8],
    external: &ExternalDecoder,
    poller: &Poller,
) -> Result<Decoded, Error> {
    let head = &bytes[..bytes.len().min(builtin::HEAD_LEN)];
    match builtin::decode(Box::new(std::io::Cursor::new(bytes.to_vec())), head, poller)? {
        builtin::Outcome::Decoded(d) => Ok(d),
        builtin::Outcome::NotBuiltIn(why) => external::decode_bytes(bytes, external, &why, poller),
    }
}

/// Whether the External decoder would be found for this setting: a path is taken on trust,
/// `Auto` looks for `ffmpeg` on `PATH`. For drivers that report an unmet environment.
pub fn external_decoder_available(setting: &ExternalDecoder) -> bool {
    external::available(setting)
}

/// Samples input: already 16 kHz mono f32, taken as they are. Not finite samples are refused,
/// because the engine's behaviour on them is undefined.
pub fn from_samples(samples: &[f32]) -> Result<Decoded, Error> {
    if let Some(i) = samples.iter().position(|s| !s.is_finite()) {
        return Err(Error::new(
            "audio_corrupt",
            format!("sample {i} is not a finite number"),
        ));
    }
    Ok(Decoded {
        samples: samples.to_vec(),
        decoder: "samples",
    })
}

/// The built-in decoder's whole-buffer half: every sample mixed down at the source rate,
/// not resampled. The reference the streamed path is tested against.
#[doc(hidden)]
pub fn decode_source_rate(bytes: &[u8]) -> Result<(Vec<f32>, u32), Error> {
    builtin::decode_source_rate(bytes)
}

fn read_head(r: &mut impl std::io::Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}
