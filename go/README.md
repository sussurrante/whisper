# Whisper for Go

Local Whisper speech-to-text for Go: the module `github.com/sussurrante/whisper-go`, the Go language package of the Sussurrante Whisper SDK ([ADR 0012](https://github.com/sussurrante/whisper/blob/main/docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)). It loads the project's Native core into your process through [purego](https://github.com/ebitengine/purego) (the FFI adapter): there is no cgo, nothing leaves the machine and there is no API key. The core is installed once by an explicit, hash-checked step and hash-checked again before every load.

**Status: first slice, nothing is released.** You can install the core, load a model from a path and transcribe a file or a buffer. Still to come: model IDs, the model cache and downloads, the samples input, the `Transcriber` fake and the docs of the whole package ([#63](https://github.com/sussurrante/whisper/issues/63)). The module is not published and its path is provisional.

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
	// Once, from a shell: go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper install
	// (or in code: w.Core().Install(ctx, nil)). A missing core fails the load with core_not_installed.
	model, err := w.Load("./ggml-base.bin") // a path; the model is fixed at load
	if err != nil {
		log.Fatal(err)
	}
	defer model.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	t, err := model.Transcribe(ctx, whisper.File("talk.mp3"), whisper.Options{Language: "en"})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(t.Text, t.Language)
}
```

- `whisper.New(opts...)` takes functional options (`WithCacheDir`, `WithMirror`, `WithCoreDir`, `WithFfmpegPath`, `WithoutFfmpeg`, `WithThreads`, `WithTimeout`, `WithLogger`, `WithHTTPClient`), because an unset setting must differ from a zero one. `Options{Language, Prompt, Threads}` is passed by value per call; the zero value is the defaults.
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

## The Native core

`Core().Install(ctx, progress)` (and the CLI's `install`) downloads the pinned archive from the project's GitHub release into `<cache>/core/<version>/<target>/`, the same directory the PHP SDK uses, so the two share one install on a host. The cache root is `WithCacheDir`, then `SUSSURRANTE_WHISPER_CACHE`, then `$XDG_CACHE_HOME/sussurrante-whisper`, then `~/.cache/sussurrante-whisper` (also on macOS). The archive's SHA-256 and each file's are checked against the pin file the module embeds, and the library is hashed again, through the descriptor it is then loaded from, before every `dlopen`. `WithCoreDir` (or `SUSSURRANTE_WHISPER_CORE_DIR`) names a directory that already holds the core; it is checked against the same pin. Nothing is ever fetched during a transcription.

The host is checked first, in Go and before any native call: an unsupported platform (no target, musl, glibc older than 2.28) is `platform_unsupported` and a CPU below the target's baseline is `cpu_unsupported`, so the core's initialisers never run on a CPU that cannot execute them. Where the module cannot run at all (another GOOS or GOARCH) it still compiles and fails the same way.

Two copies of the core at different paths cannot be loaded into one process: the static OpenMP runtime inside aborts with `OMP: Error #15`. Load the core from one directory.

## Dependency risk

purego is pinned to an exact version and is still a beta (v0.11.x). It is the module's only third-party dependency.

The specification is in the [repository](https://github.com/sussurrante/whisper/blob/main/spec/wire-format.md).
