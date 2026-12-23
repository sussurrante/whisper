# laravel-rust: a package cannot register a transcription provider (`TranscriptionProvider` is `pub(crate)`)

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`laravel-rust` 0.5.0's `ai` feature has no public transcription provider trait". Post to: an issue on [laravel/rust-framework](https://github.com/laravel/rust-framework/issues) (issues enabled, discussions disabled; its `CONTRIBUTING.md` takes no outside pull requests, every change starts as an issue). Findings: [#64](https://github.com/sussurrante/whisper/issues/64), [`docs/planning/research/laravel-rust-transcription-extension-point.md`](../planning/research/laravel-rust-transcription-extension-point.md) (F1, F2, F4); prototype `docs/planning/prototypes/laravel-rust-extension-point/`.

## Title (suggestion)

A package can't add a transcription provider: `TranscriptionProvider` is crate-private and `extend` only takes a `TextProvider`.

## Summary

We are writing a package that transcribes with a local engine (Whisper, in the same process). Text providers have an extension point (`app.ai().extend(..)`, `ai::custom_provider(..)`); transcription does not. The trait the built-in transcription providers implement is `pub(crate)`, the registry builds transcription providers from a closed `match`, and a custom driver is refused for transcription. So a package cannot register a transcription provider by name (`AI_TRANSCRIPTION_PROVIDER=whisper`, `.provider("whisper")`, a failover list) or per call. The only route that works is a loopback one: an `OpenAiCompatible` entry pointing at a local HTTP server.

## What is true (laravel-rust 0.5.0)

Versions: laravel-rust **0.5.0** (crates.io, 2026-12-22; source commit `f4b1062234b5b20f3d4de43939b1aad4339fc5a7` of laravel/rust-framework, `crates/ai`), rustc 1.100.1, Linux. 0.5.0 is the latest release (`cargo search laravel-rust`, 2026-12-23). The default branch `0.x` was at `ecb1d3f` on 2026-12-23, 55 commits past the tag and touching the same files; the lines cited here were spot-read there (the trait is still `pub(crate)`, `extend` still takes `P: TextProvider`) but nothing was re-run against `0.x`.

Paths are in `laravel-rust-ai-0.5.0/src/ai/`.

- `TranscriptionProvider` is `pub(crate) trait TranscriptionProvider: Send + Sync` (`provider.rs:156-161`); its request and response types are `pub(crate)` too (`transcription.rs:112`, `:124`). `mod provider;` is private and `ai/mod.rs` exports none of them. The five capability traits other than `TextProvider` are all `pub(crate)` (`provider.rs:36-53`, `:131-161`).
- `Drivers::extend<P: TextProvider, ..>` (`provider.rs:211`) and `custom_provider<P: TextProvider>` (`provider.rs:605`) accept a text provider only. `ProviderDefinition` is what a text driver factory receives, not a transcription definition.
- `build_transcription_provider` is a closed `match`: OpenAI, Gemini, ElevenLabs and OpenAI-compatible are built; Anthropic, Laravel Cloud, TypeSafe, xAI and `Custom(_)` return `ProviderError { failoverable: false }`: "doesn't support transcription; configure `AI_TRANSCRIPTION_PROVIDER` or select `openai`, `gemini`, or `eleven`" (`provider.rs:1276-1300`). `.provider(ai::custom_provider(x))` fails the same way in `resolve_capability_targets` (`provider.rs:875-880`).
- Both refusals happen while the targets are resolved, before the failover loop (`transcription.rs:258`, loop at `:302`). A failover list that contains a custom driver therefore fails the whole call without trying the others (prototype `a_custom_driver_in_a_failover_list_fails_the_whole_call_before_any_attempt`: the healthy second server was hit 0 times).
- The public `TranscriptionResponse` can be built by a package (all fields public), so a per-call helper outside `ai::transcribe` is possible, but it sits outside provider resolution, failover, `fake_transcriptions` and the events (the fake intercepts only `ai::transcribe`, `transcription.rs:281`).

## Reproduction

(a) The trait cannot be named. A crate with `laravel-rust = { version = "=0.5.0", default-features = false, features = ["ai"] }` and this `src/lib.rs`:

```rust
use laravel::ai::TranscriptionProvider; // not re-exported
use laravel::ai::provider::TranscriptionProvider as ViaModule; // `provider` is a private module
```

`cargo check` fails (2 errors, reproduced 2026-12-23):

```text
error[E0432]: unresolved import `laravel::ai::TranscriptionProvider`
  no `TranscriptionProvider` in `ai`
error[E0432]: unresolved import `laravel::ai::provider`
  could not find `provider` in `ai`
```

(b) A custom driver is refused for transcription, by name and per call. `Cargo.toml` of a scratch crate:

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
futures-util = "0.3"
```

`tests/register.rs`:

```rust
use laravel::ai::{self, Attachment, StepEvent, StepRequest, StepResponse, StepStream, TextProvider};
use laravel::config::ai::{Ai, ProviderConfig};
use laravel::Application;

/// All `app.ai().extend(..)` accepts is a `TextProvider`.
struct MyProvider;
impl TextProvider for MyProvider {
    async fn stream_step(&self, request: &StepRequest) -> laravel::Result<StepStream> {
        let response = StepResponse::text("hi", &request.provider, &request.model);
        Ok(Box::pin(futures_util::stream::iter([Ok(StepEvent::Finish(response))])))
    }
}

#[tokio::test]
async fn a_custom_driver_is_refused_for_transcription() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            let mut ai = Ai::default();
            ai.add_provider("mine", ProviderConfig::custom("my-driver").default_model("m"));
            config.set(ai);
        })
        .with_services(|app| {
            app.ai().extend("my-driver", async |_app, _definition| Ok(MyProvider));
        })
        .create();
    app.scope(async || {
        let audio = Attachment::from_bytes(b"RIFF....WAVE", "audio/wav").name("note.wav");
        // by name (the same happens for AI_TRANSCRIPTION_PROVIDER=mine)
        let err = ai::transcribe(audio.clone()).provider("mine").await.unwrap_err();
        println!("by name:  {err}");
        // per call
        let err = ai::transcribe(audio).provider(ai::custom_provider(MyProvider)).await.unwrap_err();
        println!("per call: {err}");
    }).await;
}
```

`cargo test --test register -- --nocapture` prints (reproduced 2026-12-23):

```text
by name:  AI provider `mine` returned an error: AI provider `mine` doesn't support transcription; configure `AI_TRANSCRIPTION_PROVIDER` or select `openai`, `gemini`, or `eleven`
per call: AI provider `custom` returned an error: custom text provider `custom` doesn't support transcription
```

The first build compiles about 380 crates.

## What would help (the maintainer's call; shapes, not a demand)

A public transcription provider trait with its request and response types, plus a way to register one by name (an `extend` for capabilities other than text, or a `TranscriptionProvider` accepted by `Drivers::extend`/`custom_provider`). The text path already shows the shape. Related prior art that is *not* this: [#1338](https://github.com/laravel/rust-framework/issues/1338) (closed) asked to let apps ask which kinds of AI a provider supports; it concerns introspection of the built-in providers, not registering one.

## What we do meanwhile (planned, nothing shipped; [#66](https://github.com/sussurrante/whisper/issues/66))

The Laravel Rust provider ships either a per-call helper that returns the framework's `TranscriptionResponse` (runs the engine on `task::spawn_blocking`; outside resolution, failover, fakes and events), or a loopback `OpenAiCompatible` entry in front of a local server (selected by name, but an HTTP hop, the 30 s default and no failover on timeout; see the two sibling drafts), or both. The maintainer chooses in #66.

## What would let us remove the workaround

The framework exposes a transcription provider trait or lets `extend` register one by name (the register row's condition). The prototype's `compile_fail` crate and `a_custom_driver_is_refused...` tests then stop failing, which is the signal to revisit.

## Prior art

Searched laravel/rust-framework on 2026-12-23 (`gh search issues --repo laravel/rust-framework`) for "transcription", "transcribe", "TranscriptionProvider", "custom provider": only #1338 and #799 (a proposal for a separate Rust port of laravel/ai, closed) matched. Repeat before posting.

## Not verified

- Anything on `laravel-rust` after 0.5.0 beyond the spot-read of `0.x`; whether a later release changes this.
- Whether a package's own `ServiceProvider::config` hook runs before the application's `Ai::from_env` (so a package could add the `Ai` entry itself): unverified; the prototype adds the entry in the application's `with_config`.
- The Gemini and ElevenLabs transcription paths, Laravel Cloud, streaming and the agent surface.
- That the framework's maintainers want transcription extensible; the design is theirs.
