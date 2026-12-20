//! Streamed resampling to 16 kHz that equals the whole-buffer result byte for byte.
//!
//! Chunking is keyed to the sample index, never to packet boundaries: input is collected into
//! fixed chunks of [`CHUNK_FRAMES`] whatever size the decoder hands over, and the end is
//! handled exactly as rubato's `process_all` handles it (a final partial chunk, then zeros
//! until the delay-trimmed output is long enough). The output length is
//! `ceil(n * 16000 / rate)` by integer arithmetic (wire-format.md).
use super::SAMPLE_RATE;
use crate::error::Error;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

pub const CHUNK_FRAMES: usize = 2048;

/// The highest source rate accepted: the FFT resampler's block size follows the reduced
/// ratio, which is unbounded for odd rates.
pub const MAX_RATE: u32 = 384_000;

/// The lowest: below it a few kilobytes of input expand to gigabytes of 16 kHz output (a 1 Hz
/// WAV of 100 000 samples is 1.6 billion), which is an allocation bomb, not audio.
pub const MIN_RATE: u32 = 1_000;

/// The engine counts samples in an `int`: the output is capped there, checked before it grows.
const MAX_OUTPUT: u64 = i32::MAX as u64;

fn too_long(total_in: u64, rate: u32) -> Error {
    Error::new(
        "audio_unsupported",
        format!(
            "{total_in} samples at {rate} Hz would give more 16 kHz samples than the engine can index (about 37 hours)"
        ),
    )
}

/// `ceil(n * 16000 / rate)`.
fn output_len(n: u64, rate: u32) -> u64 {
    (n * u64::from(SAMPLE_RATE)).div_ceil(u64::from(rate))
}

pub struct Streamed {
    inner: Option<Fft<f32>>,
    rate: u32,
    pending: Vec<f32>,
    out: Vec<f32>,
    scratch: Vec<f32>,
    to_trim: usize,
    total_in: u64,
}

impl Streamed {
    pub fn new(rate: u32) -> Result<Streamed, Error> {
        let unsupported = |m: String| Error::new("audio_unsupported", m);
        if !(MIN_RATE..=MAX_RATE).contains(&rate) {
            return Err(unsupported(format!(
                "sample rate {rate} Hz is outside the supported {MIN_RATE}-{MAX_RATE} Hz"
            )));
        }
        let (inner, to_trim, scratch) = if rate == SAMPLE_RATE {
            (None, 0, Vec::new())
        } else {
            let r = Fft::<f32>::new(
                rate as usize,
                SAMPLE_RATE as usize,
                CHUNK_FRAMES,
                1,
                FixedSync::Input,
            )
            .map_err(|e| unsupported(format!("sample rate {rate} Hz: {e}")))?;
            let (delay, max) = (r.output_delay(), r.output_frames_max());
            (Some(r), delay, vec![0.0; max])
        };
        Ok(Streamed {
            inner,
            rate,
            pending: Vec::new(),
            out: Vec::new(),
            scratch,
            to_trim,
            total_in: 0,
        })
    }

    pub fn push(&mut self, mono: &[f32]) -> Result<(), Error> {
        // Before anything grows: the output of everything pushed so far must stay indexable.
        self.total_in += mono.len() as u64;
        if output_len(self.total_in, self.rate) > MAX_OUTPUT {
            return Err(too_long(self.total_in, self.rate));
        }
        if self.inner.is_none() {
            if mono.iter().any(|s| !s.is_finite()) {
                return Err(Error::new(
                    "audio_corrupt",
                    "the audio holds a sample that is not a finite number",
                ));
            }
            self.out.extend_from_slice(mono);
            return Ok(());
        }
        self.pending.extend_from_slice(mono);
        // Strictly more than a chunk: the last chunk is always the partial one, as in
        // `process_all`, because the end of the stream is not known yet.
        while self.pending.len() > CHUNK_FRAMES {
            self.run(CHUNK_FRAMES, CHUNK_FRAMES)?;
            self.pending.drain(..CHUNK_FRAMES);
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Vec<f32>, Error> {
        let expected = output_len(self.total_in, self.rate);
        if expected > MAX_OUTPUT {
            return Err(too_long(self.total_in, self.rate));
        }
        if self.inner.is_some() && self.total_in > 0 {
            if !self.pending.is_empty() {
                let len = self.pending.len();
                self.pending.resize(CHUNK_FRAMES, 0.0);
                self.run(len, CHUNK_FRAMES)?;
            }
            self.pending.clear();
            self.pending.resize(CHUNK_FRAMES, 0.0);
            while (self.out.len() as u64) < expected {
                self.run(0, CHUNK_FRAMES)?;
            }
        }
        self.out.truncate(expected as usize);
        Ok(self.out)
    }

    /// Resample `pending[..frames]` as one chunk of `available` frames, of which `len` are real.
    fn run(&mut self, len: usize, available: usize) -> Result<(), Error> {
        let r = self.inner.as_mut().expect("a resampler");
        let input = InterleavedSlice::new(&self.pending[..available], 1, available)
            .expect("the slice holds the frames");
        let frames = self.scratch.len();
        let mut output = InterleavedSlice::new_mut(&mut self.scratch, 1, frames)
            .expect("sized by the resampler");
        let indexing = Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len: (len < CHUNK_FRAMES).then_some(len),
            active_channels_mask: None,
        };
        let (_, produced) = r
            .process_into_buffer(&input, &mut output, Some(&indexing))
            .map_err(|e| Error::new("internal", format!("resampling failed: {e}")))?;
        let skip = self.to_trim.min(produced);
        self.to_trim -= skip;
        let fresh = &self.scratch[skip..produced];
        if fresh.iter().any(|s| !s.is_finite()) {
            return Err(Error::new(
                "audio_corrupt",
                "the resampled audio holds a sample that is not a finite number",
            ));
        }
        self.out.extend_from_slice(fresh);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_output_cap_is_enforced_before_the_output_grows() {
        for rate in [16_000, 44_100] {
            let mut s = Streamed::new(rate).unwrap();
            // Pretend nearly the cap has been pushed already.
            s.total_in = (MAX_OUTPUT * u64::from(rate) / u64::from(SAMPLE_RATE)) - 10;
            let e = s.push(&[0.0; 100]).expect_err("over the cap");
            assert_eq!(e.code, "audio_unsupported", "{rate}");
            assert!(
                s.out.is_empty() && s.pending.is_empty(),
                "{rate}: grew first"
            );
        }
    }

    #[test]
    fn rates_outside_the_bounds_are_refused() {
        for rate in [0, 1, 999, 384_001] {
            assert_eq!(
                Streamed::new(rate).err().map(|e| e.code),
                Some("audio_unsupported")
            );
        }
        assert!(Streamed::new(1000).is_ok() && Streamed::new(384_000).is_ok());
    }
}
