//! #64: what is `laravel-rust` 0.5.0's extension point for a transcription provider?
//! Each test is one assertion about the framework's public API, as a package author sees it.
//! The fake "engine" stands in for a sync, CPU-bound Whisper call; nothing here is production code.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use laravel::ai::{
    self, Attachment, ProviderError, StepEvent, StepRequest, StepResponse, StepStream, TextProvider,
    TranscriptionResponse, TranscriptionSegment, TranscriptionUsage,
};
use laravel::config::ai::{Ai, OpenAiCompatible, ProviderConfig};
use laravel::{Application, task};
use serde_json::{Value, json};

// ---- loopback server: a stand-in for a local Whisper HTTP engine --------------------------------

struct Loopback {
    url: String,
    hits: Arc<AtomicUsize>,
}

/// Serves `/audio/transcriptions` on 127.0.0.1; `reply(hit_index)` gives (status, body, delay).
fn loopback(reply: impl Fn(usize) -> (u16, Value, Duration) + Send + 'static) -> Loopback {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let index = counter.fetch_add(1, Ordering::SeqCst);
            let (status, body, delay) = reply(index);
            thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                // Read headers, then the declared body, so the client never sees a reset.
                loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                thread::sleep(delay);
                let body = body.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    Loopback { url, hits }
}

fn ok_body(text: &str) -> Value {
    json!({
        "text": text,
        "language": "en",
        "duration": 2.5,
        "segments": [{ "text": text, "speaker": "SPEAKER_00", "start": 0.0, "end": 2.5 }]
    })
}

fn app_with(providers: Vec<(&'static str, ProviderConfig)>, default_transcription: Option<&str>) -> Application {
    let default_transcription = default_transcription.map(str::to_owned);
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            let mut ai = Ai::default();
            for (name, provider) in providers.clone() {
                ai.add_provider(name, provider);
            }
            if let Some(name) = &default_transcription {
                ai.default_transcription = name.clone(); // what AI_TRANSCRIPTION_PROVIDER sets
            }
            config.set(ai);
        })
        .with_services(|app| {
            app.ai().extend("fake-whisper-text", async |_app, _definition| Ok(TextOnly));
        })
        .create()
}

fn whisper(url: &str) -> ProviderConfig {
    OpenAiCompatible::new(url).transcription_model("whisper-base").into()
}

fn sample() -> Attachment {
    Attachment::from_bytes(b"RIFF....WAVE", "audio/wav").name("note.wav")
}

/// A text-only driver: the only thing `app.ai().extend(..)` accepts.
struct TextOnly;
impl TextProvider for TextOnly {
    async fn stream_step(&self, request: &StepRequest) -> laravel::Result<StepStream> {
        let response = StepResponse::text("hi", &request.provider, &request.model);
        Ok(Box::pin(futures_util::stream::iter([Ok(StepEvent::Finish(response))])))
    }
}

// ---- 1. A custom driver is text-only: every route to it for transcription is refused -----------

#[tokio::test]
async fn extend_registers_text_only_and_transcribe_refuses_it_by_name() {
    let app = app_with(vec![("mine", ProviderConfig::custom("fake-whisper-text").default_model("m").into())], None);
    app.scope(async || {
        let err = ai::transcribe(sample()).provider("mine").await.unwrap_err();
        assert!(err.to_string().contains("doesn't support transcription"), "{err}");
        let provider = err.downcast_ref::<ProviderError>().expect("a ProviderError");
        assert!(!provider.failoverable, "the refusal is not a failover trigger");
    })
    .await;
}

#[tokio::test]
async fn as_the_default_transcription_provider_the_same_refusal() {
    // AI_TRANSCRIPTION_PROVIDER=mine
    let app = app_with(vec![("mine", ProviderConfig::custom("fake-whisper-text").default_model("m").into())], Some("mine"));
    app.scope(async || {
        let err = ai::transcribe(sample()).await.unwrap_err();
        assert!(err.to_string().contains("doesn't support transcription"), "{err}");
    })
    .await;
}

#[tokio::test]
async fn a_runtime_custom_provider_instance_is_refused_per_call() {
    let app = app_with(vec![], None);
    app.scope(async || {
        let err = ai::transcribe(sample()).provider(ai::custom_provider(TextOnly)).await.unwrap_err();
        assert!(err.to_string().contains("doesn't support transcription"), "{err}");
        assert!(!err.downcast_ref::<ProviderError>().unwrap().failoverable);
    })
    .await;
}

#[tokio::test]
async fn a_custom_driver_in_a_failover_list_fails_the_whole_call_before_any_attempt() {
    let server = loopback(|_| (200, ok_body("never asked"), Duration::ZERO));
    let app = app_with(
        vec![
            ("mine", ProviderConfig::custom("fake-whisper-text").default_model("m").into()),
            ("whisper", whisper(&server.url)),
        ],
        None,
    );
    app.scope(async || {
        let err = ai::transcribe(sample()).provider(ai::failover(["mine", "whisper"])).await.unwrap_err();
        assert!(err.to_string().contains("doesn't support transcription"), "{err}");
        assert_eq!(server.hits.load(Ordering::SeqCst), 0, "the second provider was never tried");
    })
    .await;
}

// ---- 2. No framework, no call: helpers need the application's context --------------------------

#[tokio::test]
async fn transcribe_outside_the_application_scope_panics() {
    let joined = tokio::spawn(async { ai::transcribe(sample()).await }).await;
    assert!(joined.unwrap_err().is_panic());
}

// ---- 3. The loopback route: registration by name with no framework patch -----------------------

#[tokio::test]
async fn loopback_openai_compatible_provider_is_selected_by_name_and_by_default() {
    let server = loopback(|_| (200, ok_body("hello"), Duration::ZERO));
    let app = app_with(vec![("whisper", whisper(&server.url))], Some("whisper"));
    app.scope(async || {
        for response in [
            ai::transcribe(sample()).await.unwrap(),                       // AI_TRANSCRIPTION_PROVIDER
            ai::transcribe(sample()).provider("whisper").await.unwrap(),   // by name
        ] {
            assert_eq!(response.text, "hello");
            assert_eq!(response.provider, "whisper");
            assert_eq!(response.model, "whisper-base");
            assert_eq!(response.segments, vec![TranscriptionSegment::new("hello", "SPEAKER_00", 0.0, 2.5)]);
            assert_eq!(response.usage.audio_seconds, Some(2.5));
        }
    })
    .await;
}

#[test]
fn the_response_has_no_language_field() {
    // Exhaustive destructuring (no `..`): compiles only while these five fields are all there is.
    let TranscriptionResponse { text, segments, usage, provider, model } = TranscriptionResponse {
        text: String::new(),
        segments: vec![],
        usage: TranscriptionUsage::default(),
        provider: String::new(),
        model: String::new(),
    };
    let _ = (text, segments, usage, provider, model);
}

#[tokio::test]
async fn the_servers_language_is_dropped_from_the_response() {
    let server = loopback(|_| (200, ok_body("hello"), Duration::ZERO));
    let app = app_with(vec![("whisper", whisper(&server.url))], None);
    app.scope(async || {
        let response = ai::transcribe(sample()).provider("whisper").language("en").await.unwrap();
        let wire = serde_json::to_value(&response).unwrap();
        assert!(wire.get("language").is_none() && wire.get("detected_language").is_none(), "{wire}");
    })
    .await;
}

// ---- 4. Which errors fail over (loopback route) ------------------------------------------------

async fn failover_after(first: impl Fn(usize) -> (u16, Value, Duration) + Send + 'static, timeout: Option<Duration>) -> (bool, usize) {
    let primary = loopback(first);
    let backup = loopback(|_| (200, ok_body("from backup"), Duration::ZERO));
    let app = app_with(vec![("a", whisper(&primary.url)), ("b", whisper(&backup.url))], None);
    app.scope(async || {
        let mut pending = ai::transcribe(sample()).provider(ai::failover(["a", "b"]));
        if let Some(limit) = timeout {
            pending = pending.timeout(limit);
        }
        let outcome = pending.await;
        let backup_hits = backup.hits.load(Ordering::SeqCst);
        (outcome.is_ok(), backup_hits)
    })
    .await
}

#[tokio::test]
async fn http_429_503_and_5xx_fail_over() {
    for status in [429u16, 503, 500, 408] {
        let (ok, backup_hits) = failover_after(move |_| (status, json!({"error": {"message": "x"}}), Duration::ZERO), None).await;
        assert!(ok && backup_hits == 1, "status {status} should fail over");
    }
}

#[tokio::test]
async fn http_400_401_404_422_do_not_fail_over() {
    for status in [400u16, 401, 404, 422] {
        let (ok, backup_hits) = failover_after(move |_| (status, json!({"error": {"message": "x"}}), Duration::ZERO), None).await;
        assert!(!ok && backup_hits == 0, "status {status} should not fail over");
    }
}

#[tokio::test]
async fn http_402_insufficient_credits_fails_over() {
    let (ok, backup_hits) = failover_after(|_| (402, json!({"error": {"message": "x"}}), Duration::ZERO), None).await;
    assert!(ok && backup_hits == 1);
}

use laravel::http::client;

/// 0.5.0 finding: `is_failoverable` tests `error.is::<ConnectionError>()`, but the HTTP client's
/// error reaches it as the wrapping `client::Error` enum, so a timeout or a refused connection is
/// NOT treated as failoverable for the HTTP-based transcription providers. These tests pin the
/// behaviour; if a later release fixes it they fail, which is the signal to update the gap row.
#[tokio::test]
async fn a_timeout_does_not_fail_over_in_0_5_0() {
    let primary = loopback(|_| (200, ok_body("slow"), Duration::from_millis(1500)));
    let backup = loopback(|_| (200, ok_body("from backup"), Duration::ZERO));
    let app = app_with(vec![("a", whisper(&primary.url)), ("b", whisper(&backup.url))], None);
    app.scope(async || {
        let err = ai::transcribe(sample())
            .provider(ai::failover(["a", "b"]))
            .timeout(Duration::from_millis(300))
            .await
            .unwrap_err();
        assert!(err.downcast_ref::<ProviderError>().is_none(), "{err}");
        assert!(!err.is::<client::ConnectionError>(), "the bare ConnectionError type is never what arrives");
        match err.downcast_ref::<client::Error>() {
            Some(client::Error::Connection(connection)) => assert!(connection.to_string().contains("timed out")),
            other => panic!("expected client::Error::Connection, got {other:?}"),
        }
        assert_eq!(backup.hits.load(Ordering::SeqCst), 0, "the backup was not tried");
    })
    .await;
}

#[tokio::test]
async fn a_refused_connection_does_not_fail_over_in_0_5_0() {
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://{}/v1", dead.local_addr().unwrap());
    drop(dead);
    let backup = loopback(|_| (200, ok_body("from backup"), Duration::ZERO));
    let app = app_with(vec![("a", whisper(&dead_url)), ("b", whisper(&backup.url))], None);
    app.scope(async || {
        let err = ai::transcribe(sample()).provider(ai::failover(["a", "b"])).await.unwrap_err();
        assert!(matches!(err.downcast_ref::<client::Error>(), Some(client::Error::Connection(_))), "{err}");
        assert_eq!(backup.hits.load(Ordering::SeqCst), 0, "the backup was not tried");
    })
    .await;
}

// ---- 5. The per-call helper: a sync CPU-bound engine inside the framework's runtime ------------

/// The framework gives a package no way to build this inside `ai::transcribe`; this is the
/// shape of the per-call helper: same response type, our own timeout, spawn_blocking for the engine.
async fn whisper_transcribe(audio: &[u8], limit: Duration, engine: impl FnOnce(Vec<u8>) -> String + Send + 'static) -> laravel::Result<TranscriptionResponse> {
    let audio = audio.to_vec();
    let work = task::spawn_blocking(move || engine(audio));
    let text = task::timeout(limit, work).await??; // outer: TimedOut; inner: JoinError
    Ok(TranscriptionResponse {
        segments: vec![TranscriptionSegment::new(text.clone(), "", 0.0, 1.0)],
        text,
        usage: TranscriptionUsage::default(),
        provider: "whisper".into(),
        model: "base".into(),
    })
}

#[tokio::test]
async fn spawn_blocking_engine_returns_the_framework_response_type_inside_the_scope() {
    let app = app_with(vec![], None);
    app.scope(async || {
        let r = whisper_transcribe(b"pcm", Duration::from_secs(5), |b| format!("{} bytes", b.len())).await.unwrap();
        assert_eq!(r.text, "3 bytes");
    })
    .await;
}

#[tokio::test]
async fn a_timeout_abandons_the_wait_but_the_blocking_engine_keeps_running() {
    let finished = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&finished);
    let app = app_with(vec![], None);
    app.scope(async || {
        let err = whisper_transcribe(b"pcm", Duration::from_millis(100), move |_| {
            thread::sleep(Duration::from_millis(600)); // no cooperative cancellation point
            flag.store(true, Ordering::SeqCst);
            "late".into()
        })
        .await
        .unwrap_err();
        assert!(err.is::<task::TimedOut>(), "{err}");
        assert!(!finished.load(Ordering::SeqCst), "returned before the engine finished");
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert!(finished.load(Ordering::SeqCst), "the engine ran on after the timeout");
    })
    .await;
}
