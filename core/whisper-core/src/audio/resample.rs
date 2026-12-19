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
const MAX_RATE: u32 = 384_000;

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
        if rate == 0 || rate > MAX_RATE {
            return Err(unsupported(format!(
                "sample rate {rate} Hz is not supported"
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
        self.total_in += mono.len() as u64;
        if self.inner.is_none() {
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
        let expected = (self.total_in * u64::from(SAMPLE_RATE)).div_ceil(u64::from(self.rate));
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
        self.out.extend_from_slice(&self.scratch[skip..produced]);
        Ok(())
    }
}
