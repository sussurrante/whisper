# laravel-rust: the transcription response has no field for the language

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "The transcription response of `laravel-rust` and of `go.laravel.com/ai` has no language field" (the Rust half; the Go half is [`laravel-go-transcription-response-language.md`](laravel-go-transcription-response-language.md)). Post to: an issue on [laravel/rust-framework](https://github.com/laravel/rust-framework/issues) (no outside pull requests). Findings: [#64](https://github.com/sussurrante/whisper/issues/64), [`docs/planning/research/laravel-rust-transcription-extension-point.md`](../planning/research/laravel-rust-transcription-extension-point.md) F3. PHP twin, already reported by the maintainer: [laravel/ai#1320](https://github.com/laravel/ai/issues/1320) (draft [`laravel-ai-transcription-response-language.md`](laravel-ai-transcription-response-language.md)).

## Title (suggestion)

`TranscriptionResponse` has no field for the language, and the OpenAI-compatible parser drops the `language` the server returns.

## Summary

`ai::transcribe(..).language("en")` is a hint on the request. When the caller leaves it out and the server detects the language (an OpenAI-style `verbose_json` reply has a `language` field), the response has nowhere to put the answer, and the parser discards it. A nullable `language` on `TranscriptionResponse` would let a caller, and a failover chain, read what was detected.

## What is true (laravel-rust 0.5.0)

Versions: laravel-rust **0.5.0** (crates.io, 2026-12-22; source commit `f4b1062234b5b20f3d4de43939b1aad4339fc5a7` of laravel/rust-framework, `crates/ai`), rustc 1.100.1, Linux. 0.5.0 is the latest release (`cargo search laravel-rust`, 2026-12-23); `0.x` was at `ecb1d3f`, 55 commits ahead, and `TranscriptionResponse` still sits at `transcription.rs:77` there, but its fields were not re-read.

- `laravel::ai::TranscriptionResponse` (`laravel-rust-ai-0.5.0/src/ai/transcription.rs:77`) has `text`, `segments`, `usage` (tokens and `audio_seconds`), `provider` and `model`, all public; the struct is not `#[non_exhaustive]`. Segments carry `text`, `speaker`, `start_seconds`, `end_seconds`. No language, no detected language, no probability.
- The only language on the input side is `.language("en")`, an `Option<String>` hint on the pending call; the request type given to providers carries it (`language`, `transcription.rs:112-120`).
- `parse_openai_transcription_response` (`providers/mod.rs:218-274`) reads text, segments and duration and ignores a `language` key (shown below).

## Reproduction

`Cargo.toml` of a scratch crate (the same as in [`laravel-rust-connection-error-failover.md`](laravel-rust-connection-error-failover.md)):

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

`tests/repro.rs`:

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
async fn the_servers_language_is_dropped() {
    let (url, _) = server(Duration::ZERO); // replies {"text":"hello","language":"en","duration":2.5}
    app(&[("whisper", url)]).scope(async || {
        let response = ai::transcribe(audio()).provider("whisper").await.unwrap();
        println!("{}", serde_json::to_string(&response).unwrap());
        // Exhaustive destructuring: compiles only while these five fields are all there is.
        let ai::TranscriptionResponse { text, segments, usage, provider, model } = response;
        let _ = (text, segments, usage, provider, model);
    }).await;
}
```

`cargo test -- --nocapture` (reproduced 2026-12-23) prints:

```text
{"text":"hello","segments":[],"usage":{"input_tokens":0,"output_tokens":0,"audio_seconds":2.5},"provider":"whisper","model":"whisper-base"}
```

The server said `"language":"en"`; the response has no trace of it.

## Design note

Adding a public field to a struct that is not `#[non_exhaustive]` breaks code that builds or destructures it (a package that returns its own `TranscriptionResponse`, as ours would, is such code; the prototype's exhaustive destructuring stops compiling). That is acceptable in a `0.x` release and is a reason to say so in the changelog; whether to add `#[non_exhaustive]` is theirs to decide.

## What we do meanwhile (planned, nothing shipped; [#66](https://github.com/sussurrante/whisper/issues/66))

The Laravel Rust provider drops `language`, `detected_language` and the probability, says so in its docs, and sends callers who need them to the Rust language package ([ADR 0012](../adr/0012-rust-go-and-laravel-rust-go-providers.md)).

## What would let us remove the workaround

The response carries a language (the register row's condition). The provider then fills it and the docs line goes.

## Prior art

Searched laravel/rust-framework on 2026-12-23 for "transcription" and "language": nothing about a transcription language. The PHP issue is laravel/ai#1320. Repeat before posting.

## Not verified

- What any provider's API returns: not claimed beyond the stand-in server's reply above. The OpenAI `verbose_json` `language` field is the PHP draft's claim ([`maintainer-notes/laravel-ai-transcription-response-language.md`](maintainer-notes/laravel-ai-transcription-response-language.md)), not rechecked here.
- Gemini and ElevenLabs transcription parsing in laravel-rust.
- Anything after 0.5.0 beyond the spot-read of `0.x`.
