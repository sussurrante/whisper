# laravel-rust: a transcription through an OpenAI-compatible provider can't wait longer than 30 s, whatever `.timeout(..)` says

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`laravel-rust` 0.5.0 always passes a 30 s transcription timeout". Post to: an issue on [laravel/rust-framework](https://github.com/laravel/rust-framework/issues) (no outside pull requests; steps to reproduce, expected and actual, versions). Findings: [#64](https://github.com/sussurrante/whisper/issues/64), [`docs/planning/research/laravel-rust-transcription-extension-point.md`](../planning/research/laravel-rust-transcription-extension-point.md) F5. **The first fact below (a longer `.timeout(..)` has no effect) was found while drafting this report (2026-12-23), not by the #64 spike; it corrects the findings and the register row, see the correction note in each.**

## Title (suggestion)

`ai::transcribe(..).timeout(120.seconds())` can't raise the limit above 30 s for an OpenAI-compatible provider: the value goes to `total_timeout`, and each attempt still gets the HTTP client's 30 s.

## Summary

A transcription of a long recording through an OpenAI-compatible server (a local Whisper server, for example) takes longer than 30 s. The call fails with "operation timed out" after exactly 30 s, and setting `.timeout(..)` to a larger value, or to zero, changes nothing; a smaller value does lower the limit. The cause looks like the provider handing `request.timeout` to `PendingRequest::total_timeout(..)`, which documents the budget for the request *and its retries*, while the per-attempt `timeout(..)` stays at the client's 30 s default. Two related, smaller points: the transcription default is a private 30 s constant with no config-level setting, and nothing cancels a provider.

## What is true (laravel-rust 0.5.0)

Versions: laravel-rust **0.5.0** (crates.io, 2026-12-22; source commit `f4b1062234b5b20f3d4de43939b1aad4339fc5a7` of laravel/rust-framework, `crates/ai`; `laravel-rust-client` 0.5.0), rustc 1.100.1, Linux. 0.5.0 is the latest release (`cargo search laravel-rust`, 2026-12-23). The default branch `0.x` was at `ecb1d3f` on 2026-12-23, 55 commits past the tag; the 30 s constant and its use were spot-read there and look the same, but nothing was re-run against `0.x`.

- The transcription default is `const DEFAULT_TRANSCRIPTION_TIMEOUT: Duration = Duration::from_secs(30)` (`laravel-rust-ai-0.5.0/src/ai/transcription.rs:26`), applied with `pending.timeout.unwrap_or(..)` (`:264`). It is per call; the config has no global transcription timeout (read, not tested).
- The OpenAI-compatible provider sends the request with `.total_timeout(request.timeout)` (`providers/openai_compatible.rs:329`). `PendingRequest::total_timeout` is documented as "Wait at most this long for the request and all its retries, including the waits between them ... Each attempt waits for the shorter of its `timeout` and the time left", and the per-attempt `timeout` "replaces the client's, which is 30 seconds by default" (`laravel-rust-client-0.5.0/src/http/client/pending.rs:442-482`; the default is `Client::new()`, `service.rs:77`). Nothing sets the per-attempt `timeout` for this call, so the client's 30 s applies. (The same file passes a timeout to `.total_timeout(..)` at lines 70, 204 and 250 too, for the other calls; those were not read closely or tested.)
- The framework never wraps a provider in a timeout and the request carries no cancellation signal (`execute_transcription` awaits `target.provider.transcribe(&request)` directly, `transcription.rs:320`; read, not tested). Dropping the awaited future is the only abort.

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

`tests/repro.rs` (a loopback stand-in for a slow server; the four tests are the point):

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

/// Calls `whisper` against a server that takes `delay` seconds to answer; reports what happened.
async fn attempt(delay: u64, limit: Option<Duration>) {
    use std::time::Instant;
    let (url, _) = server(Duration::from_secs(delay));
    app(&[("whisper", url)]).scope(async || {
        let started = Instant::now();
        let mut pending = ai::transcribe(audio()).provider("whisper");
        if let Some(limit) = limit {
            pending = pending.timeout(limit);
        }
        let outcome = pending.await;
        println!(
            "server takes {delay}s, .timeout({limit:?}): {} after {:.1}s",
            if outcome.is_ok() { "ok" } else { "timed out" },
            started.elapsed().as_secs_f32()
        );
    }).await;
}

#[tokio::test]
async fn no_timeout_set() { attempt(33, None).await; }
#[tokio::test]
async fn a_longer_timeout() { attempt(33, Some(Duration::from_secs(120))).await; }
#[tokio::test]
async fn no_limit() { attempt(33, Some(Duration::ZERO)).await; }
#[tokio::test]
async fn a_shorter_timeout() { attempt(6, Some(Duration::from_secs(2))).await; }
```

`cargo test -- --nocapture` (reproduced 2026-12-23, finishes in about 30 s; the first build compiles about 380 crates):

```text
server takes 6s, .timeout(Some(2s)): timed out after 2.0s
server takes 33s, .timeout(None): timed out after 30.0s
server takes 33s, .timeout(Some(120s)): timed out after 30.0s
server takes 33s, .timeout(Some(0ns)): timed out after 30.0s
```

Expected: the 33 s request completes with `.timeout(120 s)` (and with a zero, "no limit"). Actual: it fails after 30.0 s in all three cases; only a shorter value takes effect.

Whether an application can raise the HTTP client's 30 s default for this provider (the provider uses the default client, `client::post(..)`) was not checked.

## What would help (the maintainer's call)

1. Make `.timeout(..)` effective as the limit for the request, for example by setting the per-attempt timeout as well as, or instead of, the total one. Whether `total_timeout` was meant is theirs to say.
2. A configurable default for the transcription timeout (on the provider config or `Ai`), instead of a private constant.
3. Optionally, a cancellation signal that reaches a provider; it matters once a package can implement a provider (see the sibling draft on the missing trait).

## What we do meanwhile (planned, nothing shipped; [#66](https://github.com/sussurrante/whisper/issues/66))

The Laravel Rust provider's per-call helper (if built) owns its timeout (ADR 0009's rule). On the loopback route the limit cannot be raised with `.timeout(..)` (above), so the docs of the Laravel Rust provider must say a recording that takes more than 30 s to transcribe fails there, and that the helper is the route for long audio. (The register row said `.timeout(..)` would be documented as the remedy; that is corrected.)

## What would let us remove the workaround

The framework makes `.timeout(..)` effective above 30 s and has a configurable (or nullable) transcription timeout, and a cancellation signal reaches the provider (the register row's condition).

## Prior art

Searched laravel/rust-framework on 2026-12-23 for "timeout default", "transcription", "total_timeout": nothing about this. [#1449](https://github.com/laravel/rust-framework/issues/1449) (closed) is about reading the HTTP *middleware's* default request timeout, a different thing. The PHP twin, laravel/ai's fixed 30 s, is [laravel/ai#1319](https://github.com/laravel/ai/issues/1319). Repeat before posting.

## Not verified

- Other providers (OpenAI, Gemini, ElevenLabs): only the OpenAI-compatible route was driven; the others share the client but were not run.
- Whether the same happens through the 0.x branch; the cited lines were only read there.
- That `total_timeout` was not intended, and whether the client default can be raised by an application.
- The lack of cancellation is read from source only.
