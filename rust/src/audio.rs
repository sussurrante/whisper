//! What a transcription is given (CONTEXT.md, Audio input).
use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// An audio input. Built with [`Audio::file`] or [`Audio::bytes`]; borrowed or owned data both
/// work, so an `Audio<'static>` can move into another thread.
///
/// The format is recognised by content, never by extension. The samples input arrives with the
/// optional surfaces (#61).
#[derive(Clone, Debug)]
pub struct Audio<'a>(Input<'a>);

#[derive(Clone, Debug)]
enum Input<'a> {
    File(PathBuf),
    Bytes(Cow<'a, [u8]>),
}

/// The input the core takes, borrowed from an [`Audio`].
pub(crate) enum Borrowed<'b> {
    File(&'b Path),
    Bytes(&'b [u8]),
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

    pub(crate) fn borrow(&self) -> Borrowed<'_> {
        match &self.0 {
            Input::File(p) => Borrowed::File(p),
            Input::Bytes(b) => Borrowed::Bytes(b),
        }
    }
}
