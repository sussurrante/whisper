# Whisper for go.laravel.com

Local Whisper transcription for the AI SDK of [`go.laravel.com`](https://pkg.go.dev/go.laravel.com/ai) (package `ai`), over the [Go language package](https://github.com/sussurrante/whisper/blob/main/go/README.md). The Native core runs inside your application's process: no service, no HTTP call, no API key, and nothing leaves the machine.

**Status: nothing is released.** The module is not published, its path (`github.com/sussurrante/whisper-laravel-go`) is provisional, and its version is `0.x` on its own until `go.laravel.com` is 1.0 or documents its extension point. It needs Go 1.27, the floor of `go.laravel.com` v0.5.0. Until the Go language package is released, the module's `go.mod` points at it with a `replace` to the monorepo's `go/` directory.

## Use

```go
import (
	laravel "go.laravel.com"
	"go.laravel.com/ai"

	laravelwhisper "github.com/sussurrante/whisper-laravel-go"
)

whisper := laravelwhisper.New() // or laravelwhisper.WithWhisper(w) for your own cache root, core directory, threads

app, err := laravel.New(laravel.Options{Packages: []laravel.Package{whisper}})
```

Then select it by name, as any provider:

```go
// AI_TRANSCRIPTION_PROVIDER=whisper selects it for every transcription:
res, err := ai.Transcribe(ai.FromPath("meeting.mp3")).Language("en").Run(ctx)

// or per call, and in a failover list, before or after a hosted provider:
res, err = ai.Transcribe(ai.FromStorage("recordings", "meeting.mp3")).
	Failover(ai.Provider("openai"), ai.Provider("whisper")).Run(ctx)
```

`ctx` must come from your application (a request, a job, a command, or `app.Context(ctx)`): the framework's `Run` needs it. The model is `ai.Transcribe(..).Model(..)`, else the language package's default model (`base`): a registry ID in the Model cache (a call never downloads: use `whisper.Models().Download` first) or a file path. Models stay loaded between calls; a model runs one transcription at a time. Call `Close` on the provider when the application stops.

`ai.CustomService("whisper", provider)` works per call without registering the package. `aitest.FakeTranscriptions` intercepts a call by the provider's name before the provider runs, so an application's tests do not run the engine.

## The name is also a text provider

`go.laravel.com` v0.5.0 registers a package's provider only as an `ai.TextProvider` (`Registrar.AIProvider` and `Options.AIProviders` take nothing else). So the provider also implements the text methods, and they return `ErrNoText`: **`whisper` is registered as a text provider that fails every prompt.** `AI_PROVIDER=whisper` or `ai.Provider("whisper")` for a prompt returns that error. Do not name it for text. If you do not want it registered as text at all, use `ai.CustomService` per call. The gap is in the [upstream gap register](https://github.com/sussurrante/whisper/blob/main/docs/upstream.md).

## What is lost

The framework's transcription response has no field for the **language, the detected language or its probability**, so they are dropped; its segments carry no speaker (empty). `ai.Transcribe(..).Language("it")` is a hint that reaches Whisper (`"auto"` or unset detects it). A caller that needs the language calls the Go language package, whose `Transcript` has them. `Diarize` is refused (Whisper does not diarize): the refusal fails over, so a provider that diarizes can follow in a failover list.

Provider options are `prompt` (string) and `threads` (integer), under the key `whisper`: `.ProviderOption("whisper", "prompt", "names")`. Any other key is `invalid_options`.

## Audio

The framework reads a path, a stored file or an upload whole into memory and hands the provider base64 `Data`; the provider decodes it and never opens a path. A **remote URL is refused** with `ai.UnsupportedAttachmentError`, which does not fail over: the framework does not fetch it and the provider makes no network call, so download it first.

## Timeout

The framework passes a `Timeout` that defaults to 120 s, never applies it to the context, and cannot tell the default from an explicit `.Timeout(120 * time.Second)`. So the provider applies it itself, through `context.WithTimeout`: **120 s counts as unset** (an explicit 120 s is lost, as laravel/ai's 30 s is in the PHP provider), `0` is no limit, a negative value is no limit, and any other value is the deadline of the call, which the Native core enforces at its next poll (at worst one encoder pass later). When unset, the language package's own default timeout (`whisper.WithTimeout`) applies, else there is none. An expired request timeout is the category `timeout`, which fails over. A deadline or cancellation of **your** context is yours: it is returned as it is (the language package's error, unwrapping to the context's) and the chain stops.

## Errors and failover

The framework fails over only for its own error types, and a timeout never fails over in its own providers. The provider therefore wraps each category that is about this provider's environment or abilities in `&ai.ProviderError{Retryable: true, Err: e}`, which carries the category as `Code` and keeps the language package's `*whisper.Error` reachable with `errors.As` and `errors.Is`. The other categories are returned unwrapped, and stop the chain ([ADR 0009](https://github.com/sussurrante/whisper/blob/main/docs/adr/0009-laravel-provider-timeout-and-failover-semantics.md)). `FailsOver(category)` is the rule. A category added by a later specification minor is decided by its group.

| Category | Group | Fails over |
|---|---|---|
| `invalid_options`, `unknown_model` | usage | no (`Diarize` is the one usage error that does) |
| `audio_unreadable`, `audio_corrupt`, `decoder_failed` | audio | no |
| `audio_unsupported` | audio | yes |
| `model_missing`, `model_corrupt`, `model_format_unsupported`, `model_load_failed` | model | yes |
| `download_failed`, `verification_failed`, `insufficient_disk_space`, `offline`, `cache_unusable` | model_management | no |
| `core_not_installed`, `core_verification_failed`, `core_version_mismatch`, `platform_unsupported`, `cpu_unsupported`, `adapter_unavailable` | native_core | yes |
| `aborted` | run_outcome | no |
| `timeout`, `inference_failed`, `core_crashed`, `internal` | run_outcome | yes |

The model-management categories come from downloading, which a call never does. With a single provider the caller still receives the wrapper, so check the category with `errors.As(err, &whisperErr)` rather than the type.

## Tested versions

CI runs the lowest `go.laravel.com` (v0.5.0, on Go 1.27.0) and the latest release (on the newest Go) on Linux x86-64, and the latest also on Linux arm64 and macOS arm64, each with the real Native core in a minimal application. Today both are v0.5.0. A `go.laravel.com` version CI did not run is unverified. The targets and floors are in the [support matrix](https://github.com/sussurrante/whisper/blob/main/docs/support-matrix.md).
