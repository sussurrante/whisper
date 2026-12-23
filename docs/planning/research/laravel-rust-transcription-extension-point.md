# laravel-rust 0.5.0: what is the extension point for a transcription provider? (#64)

Answers [#64](https://github.com/sussurrante/whisper/issues/64) from the framework's source and a throwaway prototype. Run 2026-12-23. Needed by [#66](https://github.com/sussurrante/whisper/issues/66) (the Laravel Rust provider) and [#68](https://github.com/sussurrante/whisper/issues/68) (the upstream drafts).

## Sources and provenance

| Crate | Version | crates.io SHA-256 | Source commit (`.cargo_vcs_info.json`, repo `laravel/rust-framework`) |
|---|---|---|---|
| `laravel-rust` | 0.5.0 | `2d99b45fe42abec566dc6fd0495ec19b20056152c2d6bdfa7b02236bdc29aa2f` | `f4b1062234b5b20f3d4de43939b1aad4339fc5a7` |
| `laravel-rust-ai` (the `ai` feature's crate, "internal") | 0.5.0 | `51c4a2719502bf12586a73fd4df3107f6d9057963a69b1a8f94c8dbcbbdda173` | `f4b1062234b5b20f3d4de43939b1aad4339fc5a7` (`crates/ai`) |
| `laravel-rust-core`, `laravel-rust-client` (read for `task::*` and the HTTP error) | 0.5.0 | `590e8add…e22e`, `6cdad857…086fd` | not recorded |

Paths below are in `laravel-rust-ai-0.5.0/src/ai/` unless they start with a crate name; line numbers are of those files. Toolchain: `rustc 1.100.1`, so the prototype was built and run (15 tests pass: `docs/planning/prototypes/laravel-rust-extension-point/logs/test.log`). Confidence: **H** = read in source and asserted by the prototype, **S** = read in source only, **I** = inference.

## Bottom line

**A package cannot register a transcription provider with `laravel-rust` 0.5.0, by name or per call.** The trait that built-in transcription providers implement is crate-private, the registry builds transcription providers from a closed `match` over the framework's own providers, and a custom driver is refused for transcription. This needs no more than a framework change (make the trait public, or let `extend` register one); the ADR 0012 reshape trigger "a provider cannot be built without patching the framework" is **not** met, because two routes exist (below), but neither is a native provider. **H**

Two routes work with 0.5.0 as shipped; the choice is the maintainer's (see "For #66"):

1. **Loopback route (registers by name, no patch).** The built-in `OpenAiCompatible` provider speaks `POST {base_url}/audio/transcriptions` and parses an OpenAI-shaped reply. Point its `base_url` at a local server in front of the Native core. `AI_TRANSCRIPTION_PROVIDER=whisper`, `.provider("whisper")` and failover lists all select it. It costs an HTTP server process or thread (not in-process, not offline-by-construction), a 30 s default timeout, and no failover on timeout or refused connection (finding F6). **H**
2. **Per-call helper.** A function that returns the framework's own `TranscriptionResponse`, running the engine on `task::spawn_blocking`. It sits outside the framework's resolution, failover, fakes and events. **H**

## Findings

### F1. No public transcription trait or definition (H)

- `TranscriptionProvider` is `pub(crate) trait TranscriptionProvider: Send + Sync { fn transcribe<'a>(&'a self, &'a TranscriptionRequest) -> BoxFuture<'a, Result<TranscriptionProviderResponse>> }` (`provider.rs:156-161`). Its request and response types are `pub(crate)` too (`transcription.rs:112`, `:124`).
- `ai/mod.rs` exports neither, and `mod provider;` is private (`mod.rs:22`). The prototype's `compile_fail/` crate shows both imports fail: `unresolved import laravel::ai::TranscriptionProvider` and `could not find provider in ai` (`logs/compile_fail.log`, `scripts/check_private_trait.sh`).
- `ProviderDefinition` is not a transcription definition: it is the `(name, driver, settings)` handed to a **text** driver factory (`provider.rs:175-189`). `Drivers::extend<P: TextProvider, ..>` accepts only a `TextProvider` (`provider.rs:211`); the factory result is stored as `Arc<dyn ErasedTextProvider>` (`provider.rs:191`, `:224`). `custom_provider<P: TextProvider>` likewise (`provider.rs:605`).
- The five capability traits (`EmbeddingProvider`, `ClassificationProvider`, `ImageProvider`, `AudioProvider`, `TranscriptionProvider`) are all `pub(crate)`; only `TextProvider` is an extension point (`provider.rs:36-53`, `:131-161`).

### F2. Every custom route is refused for transcription (H)

- `build_transcription_provider` is a closed match: OpenAI, Gemini, ElevenLabs, OpenAI-compatible build; `Anthropic`, `LaravelCloud`, `TypeSafe`, `Xai` and `Custom(_)` return `ProviderError { failoverable: false }` "doesn't support transcription; configure `AI_TRANSCRIPTION_PROVIDER` or select `openai`, `gemini`, or `eleven`" (`provider.rs:1276-1300`).
- `.provider(ai::custom_provider(instance))` fails the same way in `resolve_capability_targets` (`provider.rs:875-880`, "custom text provider `x` doesn't support transcription", `failoverable: false`).
- Both refusals happen while targets are being resolved, before the failover loop (`transcription.rs:258`, loop at `:302`). A failover list that contains a custom driver therefore **fails the whole call; the other providers are not tried.** Prototype: `a_custom_driver_in_a_failover_list_fails_the_whole_call_before_any_attempt` (the healthy server is hit 0 times).
- `AI_TRANSCRIPTION_PROVIDER` is read in `Ai::from_env` (`config.rs:226`, default `openai`) into the public field `Ai::default_transcription`, and `registry()` refuses to boot if that name is not a configured provider (`provider.rs:302-306`).

### F3. Request and response types (H)

The public response, `laravel::ai::TranscriptionResponse` (`transcription.rs:77`): `text: String`, `segments: Vec<TranscriptionSegment>`, `usage: TranscriptionUsage`, `provider: String`, `model: String`. All fields are public and the type is not `#[non_exhaustive]`, so a package can build one (prototype does).

- `TranscriptionSegment { text, speaker: String, start_seconds: f64, end_seconds: f64 }`: segments **with speaker** (empty string if none).
- `TranscriptionUsage { tokens: Usage, audio_seconds: Option<f64> }`: **usage: yes**, tokens plus audio duration.
- **No language, no detected language, no probability.** Confirmed by exhaustive destructuring (`the_response_has_no_language_field`) and by a server that replies `"language": "en"`: it is dropped (`parse_openai_transcription_response`, `providers/mod.rs:218-274`; prototype `the_servers_language_is_dropped_from_the_response`). The input side has `.language("en")` only as a hint, an `Option<String>` on the pending call.
- Request, as seen by built-in providers (not nameable by a package): `model`, `audio: Attachment`, `language`, `diarize: bool`, `timeout: Duration`, `headers`, `provider_options` (`transcription.rs:112-120`).
- The public `Attachment`'s resolving methods `resolve()` and `raw_bytes()` are `pub(crate)` (`message.rs:366`, `:395`). A helper outside the framework must match `AttachmentSource` itself (`Base64`, `Url`, `Path`, `Storage`) and read bytes on its own. **S**

### F4. Registration and selection (H)

- By name: only names that exist in `Ai::providers` (a `BTreeMap`; `Ai::add_provider(name, impl Into<ProviderConfig>)`, `config.rs:267`) and whose config variant is one of the four transcription-capable built-ins. Selection: `AI_TRANSCRIPTION_PROVIDER` / `Ai::default_transcription`, `.provider("name")`, `.provider(ai::failover([..]))`, or a named `Failover` entry. Per call with an inline config: `.provider(OpenAiCompatible::new(url)..)` (`impl From<OpenAiCompatible> for ProviderTarget`, `provider.rs:575`) builds an ephemeral provider.
- A package's service provider has `config(&self, config: &mut Config, env: &Env)` and `Config::get_mut::<T>()` exists (`laravel-rust-core` `config/mod.rs:418`), so a package can plausibly add the `Ai` entry itself. Not tested: the order of a package's `config` against the application's `Ai::from_env` is **unverified (I)**; the application can always add the entry in its own `with_config` (what the prototype does). The docs say a package registers a text driver in `register` with `app.ai().extend` (`docs/ai.md:499`); that path is text-only.

### F5. Runtime: a sync CPU-bound call, abort and timeout (H for the helper, S for the framework)

- The framework runs on Tokio (`rt-tokio`); `laravel::task::spawn_blocking` keeps the application context (it panics outside it, `laravel-rust-core` `task.rs:236-245`), and `task::timeout(limit, fut)` returns `TimedOut` (a 504) and drops the future.
- **The framework never aborts a provider and never wraps one in a timeout.** `request.timeout` is a plain `Duration` handed to the provider, and built-in providers only pass it to the HTTP client's `total_timeout` (`providers/openai_compatible.rs:329`). The loop in `execute_transcription` awaits `target.provider.transcribe(&request).await` directly (`transcription.rs:320`). There is no cancellation token in the request; the public `Cancelled` error is for agent runs (`error.rs`), not transcription. Dropping the awaited future (the caller's own `task::timeout` or request abort) is the only abort, and it can only act at an `.await`.
- A CPU-bound engine call on `spawn_blocking` cannot be stopped by that drop: the prototype's `a_timeout_abandons_the_wait_but_the_blocking_engine_keeps_running` shows `task::timeout` returns `TimedOut` while the blocking thread runs on to completion (no cooperative point). So abort and timeout only reach the engine if the Native core's abort hook and a deadline are wired to them (the core's abort callback, [ADR 0002](../adr/0002-rust-native-core-json-abi.md); the framework offers no abort signal to feed it); `spawn_blocking` alone does not.
- **Default timeout: 30 s**, always applied when `.timeout(..)` is omitted (`transcription.rs:26`, `:264`). It is a per-call setting; the config has no global transcription timeout. Under the loopback route a recording that takes longer than 30 s to transcribe fails. **Correction (#68, 2026-12-23): setting `.timeout(..)` does not help.** The OpenAI-compatible provider passes `request.timeout` to `PendingRequest::total_timeout(..)` (`providers/openai_compatible.rs:329`), the budget for the request and its retries, while the per-attempt `timeout` stays at the HTTP client's 30 s default (`laravel-rust-client` `pending.rs:442-482`, `service.rs:77`). Run against 0.5.0 with a server that takes 33 s: no `.timeout`, `.timeout(120 s)` and `.timeout(0)` all fail after 30.0 s; `.timeout(2 s)` on a 6 s server fails after 2.0 s (a shorter value takes effect, a longer one does not). Reproduction in `docs/upstream-drafts/laravel-rust-transcription-timeout.md`. The text before this correction, and the register row's plan to document `.timeout(..)` as the remedy for the loopback route, were wrong: on that route there is no per-call way to wait longer than 30 s.

### F6. Failover (H)

`is_failoverable` (`error.rs:216-224`) says yes for `RateLimited`, `Overloaded`, `InsufficientCredits`, a `ProviderError` with `failoverable: true`, and a `client::ConnectionError`. It runs only if there is a next target, and only inside the loop (`transcription.rs:332`). Everything else (`Error::msg`, a 4xx `ProviderError`, a refusal from F2) returns immediately.

`map_http_error` (`providers/mod.rs:433-481`), the mapping the OpenAI-compatible route uses: 402, or a body saying insufficient credits or quota → `InsufficientCredits` (fails over); 429 → `RateLimited` (fails over); 503, 529, or a body containing "overloaded" → `Overloaded` (fails over); other `>= 500` and 408 → `ProviderError { failoverable: true }`; any other status (400, 401, 404, 422 …) → `ProviderError { failoverable: false }`. Prototype: `http_429_503_and_5xx_fail_over`, `http_402_insufficient_credits_fails_over`, `http_400_401_404_422_do_not_fail_over`.

**Defect in 0.5.0: timeouts and refused connections do not fail over.** `is_failoverable` tests `error.is::<ConnectionError>()`, but the HTTP client's `?` delivers the wrapping enum `client::Error` (`Error::Connection(ConnectionError)`), so the check never matches (`laravel-rust-client` `http/client/error.rs:35-60`). The prototype pins it: `a_timeout_does_not_fail_over_in_0_5_0` and `a_refused_connection_does_not_fail_over_in_0_5_0` (backup hit 0 times; the error downcasts to `client::Error::Connection`). It affects the built-in HTTP providers too, which is not our problem to fix but means the loopback route cannot rely on "server down → next provider". The framework's own test suite has no case for it (grep of `tests/ai.rs`). **H** for the behaviour; whether upstream calls it a defect is theirs to say.

For ADR 0009's categories, a provider on a route the framework fails over from would return `ProviderError::new(name, status, msg, failoverable)` (public constructor) or one of `RateLimited`/`Overloaded`/`InsufficientCredits`. That works only on a route inside the loop (loopback, via status codes), not in the per-call helper, which is outside it. **S**

### F7. MSRV, edition, standalone use (H)

- `laravel-rust` and `laravel-rust-ai` both: `edition = "2024"`, `rust-version = "1.99"`.
- The `ai` feature is not usable without the rest of the framework: `laravel-rust-ai` calls itself "internal. Depend on `laravel-rust` instead", and every entry point reads the application's context: `ai::transcribe` calls `Registry::expect(..)`, which **panics outside `Application::scope`** (prototype `transcribe_outside_the_application_scope_panics`; `task::spawn_blocking` panics the same way). The dev build graph with `ai` and no default features is **381 distinct crates**, including the framework's core, HTTP, client, queue, redis, workflow, schedule and notifications crates.
- So a Laravel Rust provider crate must depend on `laravel-rust` (no default features, per the package guide), and the Rust language package must not.
- The fakes (`fake_transcriptions`) intercept only `ai::transcribe` (`transcription.rs:281`); a helper that bypasses it is invisible to them, and the `GeneratingTranscription`, `TranscriptionGenerated` and `TranscriptionFailed` events are public structs (`events.rs:276-311`) but only fired by `execute_transcription`; a helper would dispatch them itself via `laravel::event::dispatch` (not tried).

## For #66 (T8, the Laravel Rust provider)

1. There is no trait to implement. The ticket's "register by name" is not possible natively; decide between the loopback route and the per-call helper (or both). Recommendation to weigh, not a decision: the helper is the only one that keeps the engine in-process and the Native core's abort wired, but it gives up `AI_TRANSCRIPTION_PROVIDER`, failover lists and `fake_transcriptions`; the loopback route gives all three at the price of an HTTP hop, the 30 s default and the missing connection-error failover.
2. Whatever is chosen, say in the docs that the language, the detected language and the probability are lost (F3), and point to the language package.
3. Floors: Rust 1.99, edition 2024; depend on `laravel-rust =0.5.0` (lowest) and latest, `default-features = false`, feature `ai`. CI needs `rustc >= 1.99` on the runners.
4. Helper: read bytes from `AttachmentSource` itself (F3); run the engine on `task::spawn_blocking`; apply `task::timeout` only as a wait limit, and wire the Native core's abort hook to it, as the engine cannot be dropped (F5). Treat a request timeout of 30 s as unset only if the helper owns its own builder (ADR 0009); under the loopback route the framework always sends 30 s.
5. Errors: ADR 0009 categories map to `ProviderError { failoverable }` on the loopback route (status codes: 503/429/402 and `>=500` fail over; 4xx do not); the helper returns the same types, and failover is the caller's.
6. Add the `Ai` entry in the application's `with_config` (shown to work); a package-side `config` hook is unverified.

## Not checked

- The docs.rs and laravel.com/rust pages: the crate source supersedes them.
- Gemini, ElevenLabs transcription paths and Laravel Cloud; the streaming and agent surface.
- A package service provider's `config` ordering against the application's (F4).
- Whether `laravel-rust` 0.5.1 or newer changes any of this (only 0.5.0 was read).
