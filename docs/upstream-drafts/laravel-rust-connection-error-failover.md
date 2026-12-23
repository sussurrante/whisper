# laravel-rust: a timeout or a refused connection of an HTTP transcription provider does not fail over

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`laravel-rust` 0.5.0 treats a timeout or a refused connection of an HTTP transcription provider as not failoverable". Post to: an issue on [laravel/rust-framework](https://github.com/laravel/rust-framework/issues) (it takes no outside pull requests; its `CONTRIBUTING.md` asks for steps to reproduce, expected and actual, and the `laravel-rust` and Rust versions). Findings: [#64](https://github.com/sussurrante/whisper/issues/64), [`docs/planning/research/laravel-rust-transcription-extension-point.md`](../planning/research/laravel-rust-transcription-extension-point.md) F6; prototype `docs/planning/prototypes/laravel-rust-extension-point/` (`a_timeout_does_not_fail_over_in_0_5_0`, `a_refused_connection_does_not_fail_over_in_0_5_0`).

## Title (suggestion)

AI failover doesn't move on when a transcription provider times out or refuses the connection: `is_failoverable` never matches the wrapped `ConnectionError`.

## Summary

With a failover list of two OpenAI-compatible transcription providers, if the first one times out or its port is closed, the call fails and the second provider is never tried. HTTP 429, 402, 408, 5xx and 503 do fail over. The code in `is_failoverable` tests for a connection error, apparently so that it fails over, but the error that reaches it is the client's wrapping `Error` enum, not a bare `ConnectionError`.

## What is true (laravel-rust 0.5.0)

Versions: laravel-rust **0.5.0** (crates.io, 2026-12-22; source commit `f4b1062234b5b20f3d4de43939b1aad4339fc5a7` of laravel/rust-framework, `crates/ai`; the HTTP client is `laravel-rust-client` 0.5.0), rustc 1.100.1, Linux. 0.5.0 is the latest release (`cargo search laravel-rust`, 2026-12-23). The default branch `0.x` was at `ecb1d3f` on 2026-12-23, 55 commits past the tag and touching the same crate; the lines cited here were spot-read there and look the same, but nothing was re-run against `0.x`.

- `is_failoverable` (`laravel-rust-ai-0.5.0/src/ai/error.rs:216-224`) says yes for `RateLimited`, `Overloaded`, `InsufficientCredits`, a `ProviderError` whose `failoverable` is true, and `error.is::<crate::http::client::ConnectionError>()`.
- The OpenAI-compatible provider's transcription call is `client::post(..)...total_timeout(request.timeout).await?` (`providers/openai_compatible.rs:325-330`), so what travels up is `laravel::http::client::Error`, whose variant `Connection(ConnectionError)` is `#[error(transparent)]` (`laravel-rust-client-0.5.0/src/http/client/error.rs:35-60`; the enum is `#[non_exhaustive]`). `Error::is::<ConnectionError>()` looks at the concrete type stored, which is `client::Error`, so it is false.
- The loop in `execute_transcription` asks `is_failoverable` only when there is a next target and returns at once otherwise (`transcription.rs:320-334`).
- Status-code failures are mapped by `map_http_error` (`providers/mod.rs:433-481`) to `ProviderError`/`RateLimited`/`Overloaded`/`InsufficientCredits`, so they do fail over; the prototype asserts 429, 503, 500, 408 and 402 do and 400, 401, 404, 422 do not (`http_429_503_and_5xx_fail_over`, `http_402_insufficient_credits_fails_over`, `http_400_401_404_422_do_not_fail_over`).
- The framework's own test suite has no case for it (a grep of `tests/ai.rs` in the 0.5.0 source found none).

## Reproduction

`Cargo.toml` of a scratch crate:

```toml
[package]
name = "repro"
version = "0.0.0"
edition = "2024"
rust-version = "1.99"

[workspace]

[dev-dependencies]
laravel-rust = { version = "=0.5.0", default-features = false, features = ["ai"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread", "time"] }
serde_json = "1"
```

`tests/repro.rs` (the helpers are a loopback stand-in for a local Whisper server; the two tests are the point):

```rust
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use std::thread;

use laravel::ai::{self, Attachment};
use laravel::config::ai::{Ai, OpenAiCompatible};
use laravel::Application;

/// A stand-in OpenAI-compatible server: answers every request after `delay` with 200 and a
/// verbose_json body that includes `"language": "en"`. Returns its base URL and a hit counter.
fn server(delay: Duration) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            counter.fetch_add(1, Ordering::SeqCst);
            thread::spawn(move || {
                let mut stream = stream;
                let (mut buf, mut chunk) = (Vec::new(), [0u8; 8192]);
                loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 { break; }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        if buf.len() >= end + 4 + len { break; }
                    }
                }
                thread::sleep(delay);
                let body = r#"{"text":"hello","language":"en","duration":2.5}"#;
                let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (url, hits)
}

fn app(providers: &[(&'static str, String)]) -> Application {
    let providers = providers.to_vec();
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            let mut ai = Ai::default();
            for (name, url) in &providers {
                ai.add_provider(*name, OpenAiCompatible::new(url).transcription_model("whisper-base"));
            }
            config.set(ai);
        })
        .create()
}

fn audio() -> Attachment { Attachment::from_bytes(b"RIFF....WAVE", "audio/wav").name("note.wav") }

#[tokio::test]
async fn a_timeout_does_not_fail_over() {
    let (slow, _) = server(Duration::from_millis(1500));
    let (backup, backup_hits) = server(Duration::ZERO);
    app(&[("a", slow), ("b", backup)]).scope(async || {
        let err = ai::transcribe(audio())
            .provider(ai::failover(["a", "b"]))
            .timeout(Duration::from_millis(300))
            .await
            .unwrap_err();
        println!("error: {err}");
        println!("is ConnectionError: {}", err.is::<laravel::http::client::ConnectionError>());
        println!("is client::Error::Connection: {}", matches!(err.downcast_ref::<laravel::http::client::Error>(), Some(laravel::http::client::Error::Connection(_))));
        println!("backup hits: {}", backup_hits.load(Ordering::SeqCst));
        assert_eq!(backup_hits.load(Ordering::SeqCst), 0); // would be 1 if a timeout failed over
    }).await;
}

#[tokio::test]
async fn a_refused_connection_does_not_fail_over() {
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_url = format!("http://{}/v1", dead.local_addr().unwrap());
    drop(dead); // nothing listens here any more
    let (backup, backup_hits) = server(Duration::ZERO);
    app(&[("a", dead_url), ("b", backup)]).scope(async || {
        let err = ai::transcribe(audio()).provider(ai::failover(["a", "b"])).await.unwrap_err();
        println!("error: {err}");
        println!("backup hits: {}", backup_hits.load(Ordering::SeqCst));
        assert_eq!(backup_hits.load(Ordering::SeqCst), 0); // would be 1 if it failed over
    }).await;
}
```

`cargo test -- --nocapture` (reproduced 2026-12-23; the first build compiles about 380 crates):

```text
error: the HTTP request to http://127.0.0.1:38729/v1/audio/transcriptions failed: operation timed out
is ConnectionError: false
is client::Error::Connection: true
backup hits: 0
error: the HTTP request to http://127.0.0.1:35851/v1/audio/transcriptions failed: Connection refused (os error 111)
backup hits: 0
```

Expected: the second provider answers (`backup hits: 1`). Actual: the call fails with the first provider's error. Both tests pass today because they assert the current behaviour; if a release fixes it they fail.

## Possible direction (untested; theirs to say whether it is a defect and how to fix it)

`is_failoverable` could also accept `client::Error::Connection(_)`, for example `error.downcast_ref::<client::Error>().is_some_and(|e| matches!(e, client::Error::Connection(_)))`. We did not build or test a patch.

## What we do meanwhile (planned, nothing shipped; [#66](https://github.com/sussurrante/whisper/issues/66))

None: on the loopback route a down or slow local server does not fail over to the next provider, and the Laravel Rust provider's docs say so. The per-call helper is outside the failover loop anyway (failover is the caller's there).

## What would let us remove the workaround

`is_failoverable` sees the wrapped connection error. Then the prototype's two `..._does_not_fail_over_in_0_5_0` tests fail, and the docs line in the Laravel Rust provider goes.

## Prior art

Searched laravel/rust-framework on 2026-12-23 for "failover timeout", "ConnectionError", "transcription": nothing about this. #1352 ("Failover re-runs the whole agent loop...", closed) is about text failover and a different problem. Repeat before posting.

## Not verified

- Only the OpenAI-compatible transcription route was driven. The OpenAI, Gemini and ElevenLabs providers share the HTTP client, so the same wrapping is likely, but this was not run. Whether text, embedding or image failover through `is_failoverable` has the same effect was not checked.
- Whether upstream considers this intended; the code reads as intended to fail over.
- Anything after 0.5.0 beyond the spot-read of `0.x`.
