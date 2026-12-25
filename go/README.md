# Whisper for Go

Local Whisper speech-to-text for Go: the module `github.com/sussurrante/whisper-go`, the Go language package of the Sussurrante Whisper SDK ([ADR 0012](https://github.com/sussurrante/whisper/blob/main/docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)). It loads the project's Native core into your process through [purego](https://github.com/ebitengine/purego) (the FFI adapter): there is no cgo, nothing leaves the machine and there is no API key. The core is installed once by an explicit, hash-checked step and hash-checked again before every load.

**Status: 0.1.0, complete for spec 1.0.** `go get github.com/sussurrante/whisper-go@v0.1.0`, then install the core, download models by their Model ID, transcribe a file, a buffer or samples, and test your own code against a fake. The API may still change before 1.0. The three optional surfaces (samples input, abort, core install) are all there.

```go
package main

import (
	"context"
	"fmt"
	"log"
	"time"

	whisper "github.com/sussurrante/whisper-go"
)

func main() {
	w, err := whisper.New(whisper.WithThreads(4))
	if err != nil {
		log.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	// Once, from a shell: go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper install
	// (the Native core and the default model), or in code:
	if err := w.Core().Install(ctx, nil); err != nil {
		log.Fatal(err)
	}
	if err := w.Models().Download(ctx, "base", nil); err != nil {
		log.Fatal(err)
	}
	model, err := w.Load("base") // a Model ID of the registry, or a path; fixed at load, never downloads
	if err != nil {
		log.Fatal(err)
	}
	defer model.Close()

	t, err := model.Transcribe(ctx, whisper.File("talk.mp3"), whisper.Options{Language: "en"})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(t.Text, t.Language)
}
```

- `whisper.New(opts...)` takes functional options (`WithCacheDir`, `WithMirror`, `WithCoreDir`, `WithOffline`, `WithHFEndpoint`, `WithHFToken`, `WithDefaultModel`, `WithFfmpegPath`, `WithoutFfmpeg`, `WithThreads`, `WithTimeout`, `WithLogger`, `WithHTTPClient`), because an unset setting must differ from a zero one. `Options{Language, Prompt, Threads}` is passed by value per call; the zero value is the defaults.
- `ctx` is the only Timeout and abort: a deadline is the core's Timeout, a cancellation stops the run at the engine's next checkpoint (best effort: one encoder pass at worst, and a model load cannot be interrupted). An `*Error` of category `timeout` or `aborted` unwraps to `ctx.Err()`. `WithTimeout` wraps every call; the earlier deadline wins.
- `*Model` is a Loaded model, safe for concurrent use: calls queue behind a context-aware semaphore, so the wait counts against the Timeout (and shows in the Diagnostics as `x_wait_ms`). `Close` frees it. After `inference_failed` or `internal` it loads itself again on the next call.
- Errors are `*whisper.Error` with a `Category` that is itself an `errors.Is` target, and so is a `Group`: `errors.Is(err, whisper.CoreNotInstalled)`, `errors.Is(err, whisper.GroupNativeCore)`. Switch on categories with a `default` branch: new ones arrive with specification minors.
- `Transcript` marshals to exactly the specification's JSON (without its `Diagnostics`); `Equal` compares the specification's fields only. `Language` is `""` and `LanguageProbability` is 0 when the wire says null (a forced language has no probability).

| Go | Wire name |
|---|---|
| `WithTimeout`, a context deadline | `timeout_ms` (the time left, rounded up to whole milliseconds) |
| `WithFfmpegPath`, `WithoutFfmpeg`, neither | `external_decoder`: a path, `false`, `null` |
| `Category` | the error category, e.g. `invalid_options` |
| `Transcript.Diagnostics` | `diag` |
| `whisper.Samples` | the samples input |
| `Models().Download`, `List`, `Verify`, `Prune` | the model-management operations |

## Audio

`whisper.File(path)` and `whisper.Bytes(data)` are recognised by content (WAV, MP3, FLAC and OGG/Vorbis; anything else needs an external ffmpeg, found on `PATH` or named with `WithFfmpegPath`, off with `WithoutFfmpeg`). `whisper.Samples(s)` hands over 16 kHz mono `float32` samples as they are: no detection, no decoding. The slices are not copied; they are pinned for the call and must not be changed meanwhile. The zero `Audio` is `invalid_options`.

## Models

`Load("base")` takes a Model ID of the registry (embedded in the module, never fetched) and finds the model in the Model cache, `<cache>/models/<id>/<sha256>.bin`, the same layout the PHP SDK and the Rust crate use. It never downloads: a model that is not cached is `model_missing`, and the message names `Models().Download`. A reference with a path separator (`./my-model.bin`) is a Custom model: outside the registry and never downloaded or verified. `LoadDefault()` loads `DefaultModel()`: `WithDefaultModel`, else `whisper.DefaultModelID`.

`w.Models()` manages the cache. `Download(ctx, id, progress)` stages `<sha256>.bin.part`, resumes it after an interruption, and names the file `<sha256>.bin` only once its SHA-256 matches; the whole operation is under a per-model exclusive `flock(2)` shared with PHP and Rust, so none of them writes one model at once, and a model that is present needs no network, offline or not. `List`, `Verify` (a full re-hash, which removes a file that fails), `Prune` (stale entries only) and `Path` complete it. The download uses the standard library's `net/http` (the environment's proxy and the system's roots; `WithHTTPClient` injects a client), so purego stays the only dependency. `WithHFEndpoint` (`HF_ENDPOINT`) is a base URL that may carry a path, `WithHFToken` (`HF_TOKEN`) goes to that endpoint's origin only, never to the host a redirect leads to, and `WithOffline` (`HF_HUB_OFFLINE`) turns the network off.

## Testing your code

`whisper.Transcriber` is the one-method interface `*Model` implements. `whispertest.FakeTranscriber` stands in for it: an ordered queue of `*Transcript`, `error` or function answers, a default Transcript when the queue is empty, `Calls()` to inspect what was asked, and it is safe for concurrent use. `whisper.NewError(category, message)` makes the failures. `Models()` and `Core()` are not faked.

```go
fake := whispertest.New(&whisper.Transcript{Text: "hello"}, whisper.NewError(whisper.InferenceFailed, "boom"))
```

## The command line

`go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper <command>`: `install` (the core, then the default model), `status`, `models` (`list`, `download ID`, `verify ID`, `prune`), `doctor` and `transcribe FILE` (the default model unless `--model` names an ID or a path; Ctrl-C is the abort). The settings are flags and the same environment variables as the options.

## The Native core

`Core().Install(ctx, progress)` (and the CLI's `install`) downloads the pinned archive from the project's GitHub release into `<cache>/core/<version>/<target>/`, the same directory the PHP SDK uses, so the two share one install on a host. The cache root is `WithCacheDir`, then `SUSSURRANTE_WHISPER_CACHE`, then `$XDG_CACHE_HOME/sussurrante-whisper`, then `~/.cache/sussurrante-whisper` (also on macOS). The archive's SHA-256 and each file's are checked against the pin file the module embeds, and the library is hashed again, through the descriptor it is then loaded from, before every `dlopen`. `WithCoreDir` (or `SUSSURRANTE_WHISPER_CORE_DIR`) names a directory that already holds the core; it is checked against the same pin. Nothing is ever fetched during a transcription.

The host is checked first, in Go and before any native call: an unsupported platform (no target, musl, glibc older than 2.28) is `platform_unsupported` and a CPU below the target's baseline is `cpu_unsupported`, so the core's initialisers never run on a CPU that cannot execute them. Where the module cannot run at all (another GOOS or GOARCH) it still compiles and fails the same way.

Two copies of the core at different paths cannot be loaded into one process: the static OpenMP runtime inside aborts with `OMP: Error #15`. Load the core from one directory.

## Dependency risk

purego is pinned to an exact version and is still a beta (v0.11.x). It is the module's only third-party dependency.

The specification is in the [repository](https://github.com/sussurrante/whisper/blob/main/spec/wire-format.md).
