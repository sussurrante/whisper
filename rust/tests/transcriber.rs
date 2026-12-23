//! The `Transcriber` seam and its fake (#25 Q11), and the static guarantees the API promises
//! (#25 Q12: `Send`/`Sync`). None of this needs a model.
use std::sync::{Arc, Mutex};
use sussurrante_whisper::{
    AbortHandle, Audio, Error, ErrorCategory, FakeTranscriber, Model, Options, Segment,
    Transcriber, Transcript, Whisper,
};

fn assert_send_sync<T: Send + Sync>() {}
fn assert_send<T: Send>() {}

#[test]
fn the_types_a_caller_shares_are_send_and_sync() {
    assert_send_sync::<Whisper>();
    assert_send_sync::<Model>();
    assert_send_sync::<Error>();
    assert_send_sync::<AbortHandle>();
    assert_send_sync::<Options>();
    assert_send_sync::<Transcript>();
    assert_send::<Audio<'static>>();
    assert_send::<FakeTranscriber>();
    assert_send::<Box<dyn Transcriber>>();
}

/// Code that wants a transcription takes the trait, so a test hands it the fake.
fn first_words(t: &mut dyn Transcriber, audio: Audio<'_>) -> Result<String, Error> {
    Ok(t.transcribe(audio, &Options::new().language("en"))?.text)
}

#[test]
fn a_loaded_model_is_a_transcriber() {
    // Compile-time only: a `Model` coerces to the trait object.
    #[allow(dead_code)]
    fn coerces(m: &mut Model) -> &mut dyn Transcriber {
        m
    }
}

#[test]
fn an_empty_fake_answers_with_the_default_transcript() {
    let mut fake = FakeTranscriber::new();
    let t = fake
        .transcribe(Audio::bytes(&b"x"[..]), &Options::new())
        .unwrap();
    assert_eq!(t.text, "");
    assert_eq!(t.language.as_deref(), Some("en"));
    assert!(t.segments.is_empty());
}

#[test]
fn a_fake_answers_in_the_order_it_was_given_and_then_falls_back_to_the_default() {
    let mut fake = FakeTranscriber::new();
    fake.push_transcript(Transcript::new(
        "one",
        Some("en".into()),
        None,
        1000,
        vec![Segment::new(0, 1000, "one")],
    ));
    fake.push_error(Error::new(ErrorCategory::Timeout, "too slow"));
    fake.push_with(|audio, options| {
        let words = format!(
            "{}:{}",
            audio.as_samples().map_or(0, <[f32]>::len),
            options.requested_language().unwrap_or("-")
        );
        Ok(Transcript::new(words, None, None, 0, vec![]))
    });
    let o = Options::new().language("it");
    assert_eq!(
        first_words(&mut fake, Audio::samples(vec![0.0; 3])).unwrap(),
        "one"
    );
    let e = first_words(&mut fake, Audio::samples(vec![0.0; 3])).unwrap_err();
    assert_eq!(e.category(), ErrorCategory::Timeout);
    assert_eq!(
        fake.transcribe(Audio::samples(vec![0.0; 3]), &o)
            .unwrap()
            .text,
        "3:it"
    );
    assert_eq!(
        first_words(&mut fake, Audio::samples(vec![0.0; 3])).unwrap(),
        ""
    );
}

#[test]
fn a_fake_records_what_it_was_asked() {
    let mut fake = FakeTranscriber::new();
    let handle = AbortHandle::new();
    let options = Options::new()
        .language("it")
        .prompt("ciao")
        .threads(2)
        .timeout(std::time::Duration::from_secs(3))
        .abort(&handle);
    fake.transcribe(Audio::file("/tmp/a.wav"), &options)
        .unwrap();
    fake.transcribe(Audio::samples(&[0.5f32, -0.5][..]), &Options::new())
        .unwrap();
    fake.transcribe(Audio::bytes(vec![1u8, 2, 3]), &Options::new())
        .unwrap();

    let calls = fake.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[0].audio.as_file(),
        Some(std::path::Path::new("/tmp/a.wav"))
    );
    assert_eq!(calls[0].options.requested_language(), Some("it"));
    assert_eq!(calls[0].options.requested_prompt(), Some("ciao"));
    assert_eq!(calls[0].options.requested_threads(), Some(2));
    assert_eq!(
        calls[0].options.requested_timeout(),
        Some(std::time::Duration::from_secs(3))
    );
    assert!(calls[0].options.abort_handle().is_some());
    assert_eq!(calls[1].audio.as_samples(), Some(&[0.5f32, -0.5][..]));
    assert_eq!(calls[2].audio.as_bytes(), Some(&[1u8, 2, 3][..]));
    assert!(calls[2].options.abort_handle().is_none());
}

#[test]
fn a_boxed_fake_can_be_shared_behind_a_mutex_between_threads() {
    let shared: Arc<Mutex<Box<dyn Transcriber>>> =
        Arc::new(Mutex::new(Box::new(FakeTranscriber::new())));
    let handles: Vec<_> = (0..3)
        .map(|_| {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                shared
                    .lock()
                    .unwrap()
                    .transcribe(Audio::samples(vec![0.0f32; 4]), &Options::new())
                    .map(|t| t.text)
            })
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap().unwrap(), "");
    }
}

#[test]
fn an_abort_handle_is_shared_by_its_clones_and_stays_tripped() {
    let handle = AbortHandle::new();
    let clone = handle.clone();
    assert!(!handle.is_aborted());
    std::thread::spawn(move || clone.abort()).join().unwrap();
    assert!(handle.is_aborted());
    assert!(AbortHandle::default().abort_is_off_by_default());
}

trait OffByDefault {
    fn abort_is_off_by_default(&self) -> bool;
}
impl OffByDefault for AbortHandle {
    fn abort_is_off_by_default(&self) -> bool {
        !self.is_aborted()
    }
}
