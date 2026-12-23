//! What a transcription is given (CONTEXT.md, Audio input).
use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// An audio input. Built with [`Audio::file`], [`Audio::bytes`] or [`Audio::samples`]; borrowed or
/// owned data both work, so an `Audio<'static>` can move into another thread.
///
/// A file or a buffer is recognised by content, never by extension. A samples input is 16 kHz mono
/// `f32` taken as it is: no detection, no decoding, no resampling (Diagnostics `decoder` is
/// `samples`). A sample that is not a finite number is `audio_corrupt`.
#[derive(Clone, Debug)]
pub struct Audio<'a>(Input<'a>);

#[derive(Clone, Debug)]
enum Input<'a> {
    File(PathBuf),
    Bytes(Cow<'a, [u8]>),
    Samples(Cow<'a, [f32]>),
}

/// The input the core takes, borrowed from an [`Audio`].
pub(crate) enum Borrowed<'b> {
    File(&'b Path),
    Bytes(&'b [u8]),
    Samples(&'b [f32]),
}

impl<'a> Audio<'a> {
    /// A file input: a path.
    pub fn file(path: impl AsRef<Path>) -> Audio<'static> {
        Audio(Input::File(path.as_ref().to_path_buf()))
    }

    /// A buffer input: the bytes of an audio file in memory.
    pub fn bytes(bytes: impl Into<Cow<'a, [u8]>>) -> Self {
        Audio(Input::Bytes(bytes.into()))
    }

    /// A samples input: 16 kHz, mono, `f32` in the range -1.0 to 1.0, as they are.
    pub fn samples(samples: impl Into<Cow<'a, [f32]>>) -> Self {
        Audio(Input::Samples(samples.into()))
    }

    /// The same input with owned data, so it can outlive what it was built from.
    pub fn into_owned(self) -> Audio<'static> {
        Audio(match self.0 {
            Input::File(p) => Input::File(p),
            Input::Bytes(b) => Input::Bytes(Cow::Owned(b.into_owned())),
            Input::Samples(s) => Input::Samples(Cow::Owned(s.into_owned())),
        })
    }

    /// The path, for a file input.
    pub fn as_file(&self) -> Option<&Path> {
        match &self.0 {
            Input::File(p) => Some(p),
            _ => None,
        }
    }

    /// The bytes, for a buffer input.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match &self.0 {
            Input::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// The samples, for a samples input.
    pub fn as_samples(&self) -> Option<&[f32]> {
        match &self.0 {
            Input::Samples(s) => Some(s),
            _ => None,
        }
    }

    pub(crate) fn borrow(&self) -> Borrowed<'_> {
        match &self.0 {
            Input::File(p) => Borrowed::File(p),
            Input::Bytes(b) => Borrowed::Bytes(b),
            Input::Samples(s) => Borrowed::Samples(s),
        }
    }
}
