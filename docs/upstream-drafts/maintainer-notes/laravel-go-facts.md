# laravel/go-framework: fact sheet for the maintainer (five reports)

Not a report. Source material for five issues on [laravel/go-framework](https://github.com/laravel/go-framework/issues), prepared 2026-12-23 by an agent for [#68](https://github.com/sussurrante/whisper/issues/68). Nothing here was posted or is meant to be pasted: write each report yourself, in your own words (ADR 0001, ADR 0011, hard rule 5; the repo's `CONTRIBUTING.md` does not mention AI text, so the strict reading is the safe one).

## The repository (checked 2026-12-23)

- Default branch `0.x` (at `99b8eeb` on 2026-12-23, 25 commits past `v0.5.0`). Issues enabled, discussions disabled, no issue template. The Go module is `go.laravel.com` (one module; `ai` is a package in it, there is no module `go.laravel.com/ai`); the latest tag is v0.5.0 (`1a11404c...`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`).
- `CONTRIBUTING.md`: **no outside pull requests**; every change starts as an issue (`bug`/`enhancement`, then `approved`, then an agent opens the PR). So no draft offers a PR. A bug report wants steps to reproduce, expected, actual with the full output, and the `go.laravel.com` and Go versions. A feature request starts with the problem and an example.
- The open `ai:` issues seen (#856, #858, #828) are titled "ai: X does Y wrongly"; the drafts follow that kind of problem-first title.

## Order

1. **Registration** (`laravel-go-register-transcription-provider.md`): the one that decides the shape of our provider.
2. **Failoverable error** (`laravel-go-failoverable-error.md`) and **timeout** (`laravel-go-transcription-timeout.md`): related; post separately, link each other.
3. **Audio** (`laravel-go-attachment-reader.md`).
4. **Language** (`laravel-go-transcription-response-language.md`): last; link laravel/ai#1320 and the Rust twin.

## TARGET blocks

| Report | Title (suggestion) | Route | Verified against |
|---|---|---|---|
| Registration | A package can only register a transcription provider by also implementing `ai.TextProvider`, and the name then becomes a text provider too. | issue, feature request | v0.5.0 `3d3bdf8`; reproduced 2026-12-23 (go1.27.1) |
| Timeout | `TranscriptionRequest.Timeout` is 120 s unless set, `Run` never puts it on the context, and a provider cannot tell the default from `.Timeout(120*time.Second)`. | issue, feature request | v0.5.0; reproduced |
| Failover | A transcription failover chain moves on only for the SDK's concrete error types; a custom error can't opt in and a timeout stops the chain. | issue, feature request | v0.5.0; reproduced with stand-in providers |
| Audio | A provider receives a file's audio as one base64 string in `Attachment.Data`, with no reader, no local path it can trust and no exported decoder. | issue, feature request | v0.5.0; path and URL reproduced, storage and upload read only |
| Language | None of the transcription response types can carry a language. | issue, feature request | v0.5.0; type-level only |

Every report: say `go.laravel.com` v0.5.0 and Go 1.27.1. `0.x` moved 25 commits after the tag, touching `ai/` and `laravel.go`; spot-read there: `Registrar.AIProvider` is still typed `ai.TextProvider`, `isFailoverEligible` is unchanged. Nothing was re-run against `0.x`.

## Points where I held the claims back (on purpose)

- **Registration is not "impossible".** An earlier read said a package cannot register a transcription provider; the #65 findings corrected it: a type that also implements `ai.TextProvider` works. The gap is the forced text stub and the name becoming a failing text provider. The draft says that.
- **Connection errors do fail over** in the built-in providers (`ProviderError{Retryable: true}`); what stops the chain is a timeout (`ErrCancelled`, which is what the built-ins return when `ctx.Err() != nil`, read in `provider_http.go`, not driven against a built-in) and the absence of an interface. A workaround exists (wrap in `ProviderError{Retryable: true}` or an `As` method), so the report is a missing interface, not a block.
- **Audio:** the path and URL cases ran; storage and upload were read. The number of copies in memory is partly an inference.
- **Language:** type-level only; no built-in provider's parsing was run.
- The timeout default is 120 s here and there is no `.timeout`-has-no-effect finding like the Rust one: a custom provider simply receives the value.

## Prior art (searched 2026-12-23, repeat before posting)

`gh search issues --repo laravel/go-framework` for "transcription", "transcribe", "failover timeout", "ConnectionError", "custom provider", "TranscriptionProvider", "timeout default", "attachment base64", "language", plus the latest 100 issues and PRs by title. Nothing on any of the five gaps. Neighbours: #856 (open: mid-stream failover after bytes were streamed), #858 (open: error payloads over HTTP 200 swallowed), #828 (open: `ProviderOptions` ignored in the OpenAI-compatible request body), #411 (closed: `httpclient.Attach` with a missing file).

## What was run, what was only read

- Run 2026-12-23 with go1.27.1 against `go.laravel.com v0.5.0`: the five repro files in the drafts (the file in each draft is self-contained) and the prototype's 11 test functions.
- Read only: `aitest.FakeTranscriptions`; Gemini, ElevenLabs and Laravel Cloud media providers; the storage and upload resolution; what a built-in returns on its own timeout; the `0.x` spot-reads.
- Source: `go env GOMODCACHE`/`go.laravel.com@v0.5.0/` after any `go test` in the repro.
