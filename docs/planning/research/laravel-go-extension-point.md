# Laravel Go AI SDK: the extension point for a transcription provider

Ticket [#65](https://github.com/sussurrante/whisper/issues/65), sub-issue of [#57](https://github.com/sussurrante/whisper/issues/57). Researched 2026-12-23.

**Source quoted:** `github.com/laravel/go-framework`, tag `v0.5.0` (annotated tag object `1a11404c6f7a053b99efbf259c02f9d7d99c982c`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`, 2026-12-22), the same commit the Go module proxy serves as `go.laravel.com@v0.5.0`. Read from a shallow clone of the tag, in a scratch directory (not kept). `file:line` below are at that commit. Nothing from the clone was built or run; the prototype is its own module that depends on `go.laravel.com v0.5.0`.
Tags: **[src]** read in the source; **[run]** asserted by the prototype ([`docs/planning/prototypes/laravel-go-extension-point/`](../prototypes/laravel-go-extension-point/README.md), 11 test functions, all pass, Go 1.27.1); **[inf]** inference.

## Bottom line

**A package can register a named transcription provider that `AI_TRANSCRIPTION_PROVIDER` selects, through `Registrar.AIProvider`, if the provider type also implements `ai.TextProvider`.** The earlier conclusion, from a summary of pkg.go.dev (it cannot), is corrected. The type system, not the registry, is what gets in the way: `Registrar.AIProvider` and `Options.AIProviders` are typed `ai.TextProvider`, but the registry they feed stores the value as a generic service and the transcription lookup type-asserts it to `ai.TranscriptionProvider`. So the Laravel Go provider is one type with the three transcription methods plus stub text methods (see "Costs"). [src, run]

The documented per-call `ai.CustomService` also works, and stays as the floor for a user who does not want the text stub's side effects. `Registry.RegisterService`, the one call that takes a transcription-only value, is reachable only from application code holding the `*App`, not from a package. [src, run]

## 1. Registration and selection

- **`Registry`** (`ai/provider.go:293`) keeps `providers map[string]TextProvider` and `services map[string]any`. `RegisterProvider(name, TextProvider)` (`:355-363`) writes **both** maps; `RegisterService(name, any)` (`:368-377`) writes `services`, and `providers` only if the value is a `TextProvider`. [src]
- **`laravel.New`** builds the registry (`laravel.go:569`) and feeds it, in this order: `packages.aiProviders`, then `options.AIProviders` (both through `RegisterProvider`, `:570-575`), then the two driver maps. An application's name replaces a package's; a package's name replaces a built-in. A name two packages both register is a `New` error (`package.go:367`). [src]
- **`Registrar`** (`package.go:59`) has `AIProvider(name, ai.TextProvider)` (`:361`) and `AIDriver(name, ai.DriverFactory)` (`:380`) and nothing else AI. `grep` for `RegisterService` and `CustomService` over the whole tag finds only `ai/provider.go` and `docs/ai.md:375`: **no `Registrar` or `Options` field forwards to `RegisterService`.** `Options.AIProviders` is typed `map[string]ai.TextProvider` (`laravel.go:272`). A transcription-only type does not compile there. [src; the not-a-`TextProvider` fact is asserted by `TestTranscriptionOnlyTypeIsNotATextProvider`, run]
- **Selection.** `config.AI.TranscriptionProvider` is read from `AI_TRANSCRIPTION_PROVIDER`, **lowercased**, default `"openai"` (`config/ai.go:23-25`, `:282`). `PendingTranscription.Run` calls `reg.resolveTranscriptionProviders(p.provider)` (`ai/transcription.go:179`), which falls back to that default when no target is set (`ai/provider.go:864-875`), turns a name into `r.services[name]` (`:661-668`) and type-asserts `svc.(TranscriptionProvider)` (`:804`, error "provider %q does not support transcription"). Resolution is lazy: an unknown name makes `Run` fail with `unknown provider "<name>"`, not `New`. [src, run]
- **Per call**, `ai.Provider("whisper")` selects the registered one, `ai.CustomService("whisper", p)` a one-off value (`ai/provider.go:227`, any `any`, no registration), and `.Failover(t1, t2, ...)` takes an ordered chain of either (`:239`; transcription allows failover, embeddings do not, `:787`). [src, run]
- **Registrar-registered type that is also an `ai.TextProvider`:** the same name is also a valid `AI_PROVIDER` / `ai.Provider` text target. With stubs that return an error, `AI_PROVIDER=whisper` makes every prompt fail with that error. [run]
- **Name.** The registry key is only the lookup. The response's `Provider`, the events, the fake hook, the span and `ProviderOption(provider, key, v)` all use `provider.Name()` (`ai/transcription.go:210-250`, `mergeProviderOptions` `ai/embeddings.go:1308`). Registering `"whisper"` with `Name() == "whisper-local"` delivers only options given under `"whisper-local"`. `Name()` must equal the registered, lowercase key. [src, run]
- **Registry from a package:** `ai.From(ctx)` needs a context carrying the application scope (`ai/provider.go:484`, `internal/scope`), so `Run` works only inside a real `laravel.App` (use `app.Context(ctx)`; a request, job or command ctx already has it). `Options.Services func(env, *App) any` (`laravel.go:316`) gets the `*App`, so application code can `ai.From(app.Context(ctx)).RegisterService(...)` with a transcription-only type [run]; a package has no equivalent hook (its `Register` gets a `*Registrar` only). Calling it lazily from a package's tick, listener or command with a scoped ctx would work [inf], but it is racy with the first request and not a registration.

## 2. Types (v0.5.0, `ai/transcription.go`)

```go
type TranscriptionProvider interface {                                   // :63
    Name() string
    DefaultTranscriptionModel() string
    Transcribe(ctx context.Context, req TranscriptionRequest) (*TranscriptionProviderResponse, error)
}
type TranscriptionRequest struct {                                       // :42
    Model string; Audio Attachment; Language string; Diarize bool
    ProviderOptions map[string]any; Headers map[string]string; Timeout time.Duration
}
type TranscriptionProviderResponse struct { Text string; Segments []TranscriptionSegment; Usage TranscriptionUsage; Model string } // :54
type TranscriptionResponse struct { Text; Segments; Usage; Provider string; Model string }                                          // :32
type TranscriptionSegment struct { Text, Speaker string; StartSeconds, EndSeconds float64 }                                          // :15
type TranscriptionUsage struct { Usage /* token counts */; AudioSeconds *float64 }
```

All as the pkg.go.dev summary said. [src] Notes:

- **Language.** The only language is the request's `Language`, an ISO-639-1 hint (`PendingTranscription.Language(code)`); `""` means "detect". **No response type has a language field**, and `Usage` is five token counters plus `AudioSeconds`: nowhere to put a detected language or its probability. `ProviderOptions` and `Headers` are request-only. `TestResponseHasNoLanguageField` fails the day one appears. [src, run] The `TranscriptionGenerated` event carries only `Provider`, `Model`, `SegmentCount`, `Usage`, `Duration` (`ai/events.go:231`; `docs/ai.md:2428`). [src]
- **Segments** are documented as diarized output, but the type does not forbid timestamped non-diarized segments; the OpenAI provider parses `segments` whenever present (`ai/provider_openai_media.go:701`). The framework passes them through as returned. [src]
- **`Diarize`** is a bool the provider must handle; Whisper has no diarization, so the provider returns an error for it (the choice is #67's; ADR 0009's `UnsupportedFeature` analogue). [inf]
- **Model.** `Run` resolves it: explicit `.Model()`, else a target's named model, else `DefaultTranscriptionModel()`; the OpenAI-only `-diarize` rewrite is keyed on `Name() == "openai"` (`:200-201`). So the Laravel Go provider's `DefaultTranscriptionModel()` should return the Whisper model id the language package resolves. [src]
- **Audio** (`ai/message.go:187`, `Run` resolves it at `ai/transcription.go:185`): `FromPath`, `FromStorage`/`FromDisk` and `FromUpload` are **read whole into memory and base64-encoded into `Data`** before the provider is called, `Kind` becomes `base64`, `MediaType` is guessed from the extension (`audio/wav`, `audio/mpeg`, `audio/mp4`, `audio/ogg` from `.wav .mp3 .m4a .ogg`; any other extension falls to Go's `mime.TypeByExtension`, which depends on the host's mime tables, else `application/octet-stream`), and `Path` stays on the struct (for a local path it is still the file; for storage it is the disk-relative path, not local). `FromURL` reaches the provider **unresolved** (`Kind url`, `Data` empty). The helper that decodes `Data` (`resolvedAttachmentBytes`, `ai/media.go:251`) is unexported, so the provider decodes base64 itself. [src; the path and URL cases run, storage and upload read only] So a multi-hour file costs memory twice before the Native core sees it; `resolve` sets `Kind` to `base64` for path, storage and upload alike (`ai/message.go:304`, `:319`, `:340`), so a provider cannot tell a local path from a disk-relative storage path, and a relative path is relative to the app's base path: **the provider should always decode `Data`** and never open `Path`. [src; `FromPath` run, storage and upload read only]
- **Fakes.** `Run` calls `reg.TranscriptionFakeHook()` before the provider (`:233`); `aitest.FakeTranscriptions` (`aitest/fakes.go:1068`) installs one, so tests of apps using our provider are intercepted by name before it runs. [src]

## 3. Timeout, ctx and failover

- **`req.Timeout`** is `120 * time.Second` by default (`ai/transcription.go:91`) and `.Timeout(d)` replaces it. `Run` **never applies it to ctx**: the provider's ctx is the caller's ctx plus a tracing span (`:221`, `:239`). Built-in providers apply it themselves with `context.WithTimeout` when `timeout > 0` (`ai/provider_http.go:24`, `:87`), so `Timeout(0)` means "none" there. A custom provider that ignores `Timeout` is never cut off by the framework. [src, run]
- The default 120 s **cannot be told from an explicit `.Timeout(120*time.Second)`** (the request carries a value, not a "set" flag): the same shape as laravel/ai's 30 s ([laravel/ai#1319](https://github.com/laravel/ai/issues/1319), ADR 0009), but here only `0` is a clean "no limit". [src, run]
- **`ctx`** is passed through unchanged, so the caller's deadline and cancellation are visible; `Run` does not check `ctx` between candidates and passes an already-cancelled ctx to the provider. [run]
- **Failover** happens only to a **non-final** candidate (`idx < len(candidates)-1`, `ai/transcription.go:251`) and only when `isFailoverEligible(err)` (`ai/errors.go:209-236`) says so, by `errors.As` on **concrete SDK types**; there is no interface a custom error can implement (nothing like laravel/ai's `FailoverableException`). The table is asserted by `TestFailoverEligibility` (21 cases, run):

  | Error from the provider | Next provider tried? |
  |---|---|
  | `*ai.RateLimitedError` | yes, unless `Permanent` |
  | `*ai.OverloadedError` | yes |
  | `*ai.InsufficientCreditsError` | yes |
  | `*ai.ProviderError` with `Retryable`, or `Status` 408, 429 or >= 500 | yes |
  | `*ai.ProviderError` with another or no status, `*ai.UnsupportedAttachmentError` | no |
  | any of the above wrapped with `fmt.Errorf("%w")` | as the wrapped one (`errors.As`) |
  | **`ai.ErrCancelled`** (read in the source, no test drives a built-in; what the built-ins return when their own timeout or the caller's ctx ends the call: `ai/provider_http.go:48`, `:107`) | **no** |
  | `context.DeadlineExceeded`, `context.Canceled`, any plain `error` | **no** |

  So **a timeout does not fail over in the framework's own providers**; the assumption that a timeout fails over (ADR 0009's category list) does not hold at v0.5.0 for the framework's own providers. A 5xx or a connection error does (a built-in maps a transport error to `ProviderError{Retryable: true}`). [src, run]
- **Mapping a custom error.** Two routes, both asserted: wrap it, `&ai.ProviderError{Provider: "whisper", Retryable: true, Err: ownErr}` (`Unwrap` keeps the original reachable with `errors.As`); or give the own type an `As(any) bool` that fills a `**ai.RateLimitedError` (or the other concrete types) target. An unwrapped own type stops the chain. [run] For #67, per ADR 0009: failoverable categories become `ProviderError{Retryable: true}` (or `OverloadedError` for "unavailable"), non-failoverable ones (`audio_corrupt`, `aborted`, usage) a plain wrapped error or `UnsupportedAttachmentError` for a URL. The provider's own timeout (a Native core `timeout` category, which ADR 0009 fails over) must be mapped to `Retryable: true` explicitly, and a **caller** ctx cancellation to `ai.ErrCancelled`-style, not retryable, so the two are told apart. [inf]
- A provider that wants to honour `req.Timeout` and ctx maps `min(req.Timeout, ctx deadline)` onto the SDK's timeout and abort hook, treating `Timeout == 120 s` as unset like ADR 0009 treats 30 s [inf, decision for #67].

## 4. Imports, module and floor

- `go.laravel.com` is **one module**; `ai` is a package in it (`go.laravel.com/ai`). The module proxy has `go.laravel.com` v0.1.0 to v0.5.0 and **no module `go.laravel.com/ai`**, so "depend on `go.laravel.com/ai` 0.5.0" means requiring the whole `go.laravel.com v0.5.0` module. [src: `go.mod` `module go.laravel.com`; proxy `@v/list`]
- `go.mod`: **`go 1.27`** [src]. The package uses `encoding/json/v2` (`ai/media.go`). The prototype built and ran with go1.27.1; an older toolchain is refused by the `go` line [inf, not run: no older toolchain was tried].
- From the prototype module, `go list -deps go.laravel.com/ai`: **319 packages**, **58 under `go.laravel.com`** (`ai` imports `auth`, `broadcast`, `cache`, `config`, `crypt`, `db`, `event`, `httpclient`, `schema`, `storage`, `str`, `web`, and internal `scope`, `fake`, `telemetry`; those pull in `mail`, `session`, `model`, `vite`, `validation`, and so on), plus 9 third-party modules (`xxhash`, `mimetype`, `go-pluralize`, `godotenv`, `x/crypto`, `x/net`, `x/text`, `otel`, `otel/trace`). `go.sum` has 115 lines. No database driver or Redis client is **compiled** in for `ai` alone; they are in the module graph. [`go list` output from the prototype module, not read from the source; not a test]
- **How far `ai` stands alone:** a type implementing `ai.TranscriptionProvider` can be built and unit-tested with no application, but `ai.Transcribe(...).Run(ctx)` needs `ai.From(ctx)`, which needs a context from a real `laravel.App` (`internal/scope` cannot be imported); `laravel.New` with an explicit `config.NewEnv(map)` and no database works [run]. So the Laravel Go provider's own tests build a minimal `laravel.App` like the prototype's.

## 5. Costs of the Registrar route

1. A `TextProvider` stub (`DefaultModel`, `GenerateText`, `StreamText` returning an error). The name is then also an `AI_PROVIDER` / `ai.Provider` text target that fails on every prompt, and `ai.Prompt` over `AI_PROVIDER=whisper` returns the stub's error. [run]
2. Registering `RegisterProvider` also replaces a built-in of the same name; the provider must use a name of its own (`whisper`). [src]
3. A user who prefers no stub registers with `ai.CustomService` per call, or from `Options.Services` with `RegisterService`. [run]

## What #67 (T9) needs

- Name `whisper`, lowercase; `Name()` returns exactly it.
- One type: transcription methods plus text stubs, registered by a `laravel.Package.Register` through `app.AIProvider("whisper", p)`; tested by building a `laravel.App` with `Options.Env`.
- Always decode `req.Audio.Data` (base64), never open `Path`; refuse `url` (`Kind == url`).
- `req.Language` to the Whisper `language` option; no way to return the detected language or probability (upstream-gap row).
- Own timeout mapping (`Timeout == 120 s` as unset, `0` as none) and ctx cancellation to the SDK's abort; error table in section 3.
- Segments pass through; no speaker, so `Diarize` is refused.
- CI on the lowest and latest `go.laravel.com` (v0.5.0 and the newest tag) with Go 1.27.
- Support-matrix wording: the module is `go.laravel.com`, not `go.laravel.com/ai`.

## Not verified

- A Go toolchain older than 1.27 was not tried. Behaviour on a `go.laravel.com` later than v0.5.0 was not read (the `0.x` branch moves).
- `aitest.FakeTranscriptions` was read, not run.
- The Laravel Cloud and other media providers (`provider_gemini_media.go`, `provider_elevenlabs.go`) were not compared; only OpenAI's `Transcribe` and the shared HTTP helper were read.
- Nothing was posted upstream (hard rule 5); the upstream report is #68's.
