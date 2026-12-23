//! The seam: what an application depends on instead of [`Model`](crate::Model), and a fake for its
//! tests (#25 Q11).
use crate::audio::Audio;
use crate::error::Error;
use crate::options::Options;
use crate::transcript::Transcript;
use std::collections::VecDeque;

/// Something that turns audio into a [`Transcript`]: a [`Model`](crate::Model), or a
/// [`FakeTranscriber`] in a test. Object-safe, so an application can hold a `Box<dyn Transcriber>`.
///
/// Loading is construction and releasing is drop, so unlike the PHP SDK's seam there is no
/// `preload` or `release`.
pub trait Transcriber: Send {
    /// Transcribe one audio input, as [`Model::transcribe`](crate::Model::transcribe) does.
    fn transcribe(&mut self, audio: Audio<'_>, options: &Options) -> Result<Transcript, Error>;
}

/// One call a [`FakeTranscriber`] received.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FakeCall {
    pub audio: Audio<'static>,
    pub options: Options,
}

type Responder = Box<dyn FnMut(&Audio<'_>, &Options) -> Result<Transcript, Error> + Send>;

enum Reply {
    Transcript(Box<Transcript>),
    Error(Error),
    With(Responder),
}

/// A [`Transcriber`] for tests: it answers from a queue, in order, and remembers its calls.
///
/// When the queue is empty it answers with a default Transcript: empty text, language `en`, no
/// segments.
#[derive(Default)]
pub struct FakeTranscriber {
    replies: VecDeque<Reply>,
    calls: Vec<FakeCall>,
}

impl FakeTranscriber {
    /// A fake with nothing queued.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue a Transcript as the answer to the next call that has no earlier one waiting.
    pub fn push_transcript(&mut self, transcript: Transcript) -> &mut Self {
        self.replies
            .push_back(Reply::Transcript(Box::new(transcript)));
        self
    }

    /// Queue an error.
    pub fn push_error(&mut self, error: Error) -> &mut Self {
        self.replies.push_back(Reply::Error(error));
        self
    }

    /// Queue a function that decides the answer from the call.
    pub fn push_with(
        &mut self,
        responder: impl FnMut(&Audio<'_>, &Options) -> Result<Transcript, Error> + Send + 'static,
    ) -> &mut Self {
        self.replies.push_back(Reply::With(Box::new(responder)));
        self
    }

    /// The calls received so far, in order.
    pub fn calls(&self) -> &[FakeCall] {
        &self.calls
    }

    /// The Transcript given when the queue is empty.
    fn default_transcript() -> Transcript {
        Transcript::new("", Some("en".into()), None, 0, Vec::new())
    }
}

impl Transcriber for FakeTranscriber {
    fn transcribe(&mut self, audio: Audio<'_>, options: &Options) -> Result<Transcript, Error> {
        let answer = match self.replies.pop_front() {
            Some(Reply::Transcript(t)) => Ok(*t),
            Some(Reply::Error(e)) => Err(e),
            Some(Reply::With(mut f)) => f(&audio, options),
            None => Ok(Self::default_transcript()),
        };
        self.calls.push(FakeCall {
            audio: audio.into_owned(),
            options: options.clone(),
        });
        answer
    }
}
