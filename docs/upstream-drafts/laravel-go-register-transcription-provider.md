# laravel-go: a package can't register a transcription-only provider (`Registrar.AIProvider` takes only `ai.TextProvider`)

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`go.laravel.com` (package `ai`) has no way for a package to register a transcription-only provider". Post to: an issue on [laravel/go-framework](https://github.com/laravel/go-framework/issues) (issues enabled, discussions disabled; its `CONTRIBUTING.md` takes no outside pull requests, every change starts as an issue, and asks for steps to reproduce, expected and actual, and the `go.laravel.com` and Go versions). Findings: [#65](https://github.com/sussurrante/whisper/issues/65), [`docs/planning/research/laravel-go-extension-point.md`](../planning/research/laravel-go-extension-point.md) (sections 1 and 5 of the findings); prototype `docs/planning/prototypes/laravel-go-extension-point/`.

## Title (suggestion)

A package can only register a transcription provider by also implementing `ai.TextProvider`, and the name then becomes a text provider too.

## Summary

A package that provides local transcription can register `whisper` so that `AI_TRANSCRIPTION_PROVIDER=whisper` selects it, but only if its provider type also implements `ai.TextProvider`: `Registrar.AIProvider` and `Options.AIProviders` are typed `ai.TextProvider`. The registry underneath keeps the value as a generic service and the transcription lookup type-asserts it to `ai.TranscriptionProvider`, and `Registry.RegisterService` takes any capability; but nothing a package can reach calls it. So the package ships text stubs that return an error, and `AI_PROVIDER=whisper` then selects a text provider that fails on every prompt.

## What is true (go.laravel.com v0.5.0)

Versions: `go.laravel.com` **v0.5.0** (tag object `1a11404c6f7a053b99efbf259c02f9d7d99c982c`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`, 2026-12-22; the module proxy serves the same commit), Go 1.27.1, Linux. v0.5.0 is the latest tag (`go list -m -versions go.laravel.com`, 2026-12-23). The default branch `0.x` was at `99b8eeb` on 2026-12-23, 25 commits past the tag and touching `ai/` and `laravel.go`; the lines cited here were spot-read there where noted and look the same, but nothing was re-run against `0.x`.

- `Registrar.AIProvider(name string, provider ai.TextProvider)` (`package.go:361`) and `Registrar.AIDriver` (`:380`) are the only AI methods of `Registrar`; `Options.AIProviders` is `map[string]ai.TextProvider` (`laravel.go:272`).
- `Registry.RegisterProvider` writes the `TextProvider` into both the `providers` and the `services` map; `Registry.RegisterService(name, any)` writes `services` and, only for a `TextProvider`, `providers` (`ai/provider.go:355-377`). `PendingTranscription.Run` resolves a name through `services` and type-asserts `svc.(TranscriptionProvider)` (`ai/provider.go:804`).
- A grep of the tag for `RegisterService` and `CustomService` finds them only in `ai/provider.go` and `docs/ai.md:375`: no `Registrar` or `Options` field forwards to `RegisterService`. `Options.Services func(env, *App) any` (`laravel.go:316`) receives the `*App`, so application code can call `ai.From(app.Context(ctx)).RegisterService(..)` with a transcription-only type (prototype `TestOptionsServicesCanRegisterService`); a package's `Register` gets a `*Registrar` only.
- The documented per-call route, `ai.CustomService("whisper", p)`, works without a stub (`TestCustomServicePerCall`).
- Consequence of the stub: with `AI_PROVIDER=whisper` every `ai.Prompt` fails with the stub's error (shown below).

## Reproduction

A package registers a provider through `Registrar.AIProvider`. The transcription-only type does not compile there; the same type with text stubs works, is selected by `AI_TRANSCRIPTION_PROVIDER=whisper`, and also answers `AI_PROVIDER=whisper`.

```sh
mkdir repro && cd repro
cat > go.mod <<'EOF'
module example.invalid/repro

go 1.27

require go.laravel.com v0.5.0
EOF
# save the file below as repro_test.go, then:
go mod tidy && go test -count=1 -v ./...
```

```go
package repro

import (
	"context"
	"errors"
	"fmt"
	"iter"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/ai"
	"go.laravel.com/config"
)

// A transcription-only provider: the three methods of ai.TranscriptionProvider and nothing else.
type whisper struct {
	do   func(ctx context.Context, req ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error)
	seen []ai.TranscriptionRequest
	ctxs []context.Context
}

func (w *whisper) Name() string                      { return "whisper" }
func (w *whisper) DefaultTranscriptionModel() string { return "base" }
func (w *whisper) Transcribe(ctx context.Context, req ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
	w.seen, w.ctxs = append(w.seen, req), append(w.ctxs, ctx)
	if w.do != nil {
		return w.do(ctx, req)
	}
	return &ai.TranscriptionProviderResponse{Text: "hello"}, nil
}

// The same type with ai.TextProvider stubs: the only thing Registrar.AIProvider accepts.
type whisperWithText struct{ *whisper }

func (whisperWithText) DefaultModel(ai.Model) string { return "unsupported" }
func (whisperWithText) GenerateText(context.Context, ai.TextRequest) (ai.TextStep, error) {
	return ai.TextStep{}, errors.New("whisper does not generate text")
}
func (whisperWithText) StreamText(context.Context, ai.TextRequest) iter.Seq2[ai.StreamChunk, error] {
	return func(yield func(ai.StreamChunk, error) bool) { yield(ai.StreamChunk{}, errors.New("whisper does not generate text")) }
}

// A package, as a third party would write one.
type pkg struct{ p ai.TextProvider }

func (k pkg) Register(r *laravel.Registrar) error { r.AIProvider("whisper", k.p); return nil }

func app(t *testing.T, env map[string]string, opts laravel.Options) context.Context {
	t.Helper()
	opts.Env = config.NewEnv(env)
	a, err := laravel.New(opts)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = a.Close() })
	return a.Context(context.Background())
}

func clip() ai.Attachment { return ai.FromBytes([]byte("RIFFfake"), "audio/wav") }

// 1. A package can register a transcription provider only if it is also a text provider.
func TestRegistration(t *testing.T) {
	var transcriptionOnly any = &whisper{}
	_, isText := transcriptionOnly.(ai.TextProvider)
	fmt.Println("transcription-only type is an ai.TextProvider:", isText)
	// r.AIProvider("whisper", &whisper{}) does not compile: *whisper does not implement ai.TextProvider

	ctx := app(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper", "AI_PROVIDER": "whisper"},
		laravel.Options{Packages: []laravel.Package{pkg{whisperWithText{&whisper{}}}}})
	res, err := ai.Transcribe(clip()).Run(ctx)
	fmt.Println("transcription:", res.Text, err)
	_, err = ai.Prompt("hi").Run(ctx) // the name is now also the text provider
	fmt.Println("prompt with AI_PROVIDER=whisper:", err)
}
```

Output (`go test -count=1 -v`, reproduced 2026-12-23):

```text
transcription-only type is an ai.TextProvider: false
transcription: hello <nil>
prompt with AI_PROVIDER=whisper: whisper does not generate text
```

Replacing the stub by `r.AIProvider("whisper", &whisper{})` (a type with only `Name`, `DefaultTranscriptionModel`, `Transcribe`) does not compile:

```text
cannot use &whisper{} (value of type *whisper) as ai.TextProvider value in argument to r.AIProvider: *whisper does not implement ai.TextProvider (missing method DefaultModel)
```

## What would help (the maintainer's call; shapes, not a demand)

A way for a package to register a provider of another capability: a `RegisterService` forwarder on `Registrar` (and `Options`), or a transcription-typed `Registrar.AITranscriptionProvider`. The documented `ai.CustomService` shows the framework already treats the capability providers as `any` underneath.

## What we do meanwhile (planned, nothing shipped; [#67](https://github.com/sussurrante/whisper/issues/67))

The Laravel Go provider is one type with the transcription methods and `ai.TextProvider` stubs that return an error, registered with `Registrar.AIProvider`, so that `AI_TRANSCRIPTION_PROVIDER=whisper` selects it; the name is then also a text provider that fails on every prompt. `ai.CustomService` stays as the per-call option. The docs of the provider say so.

## What would let us remove the workaround

`Registrar` and `Options` register any capability (a `RegisterService` forwarder, or a transcription-typed `Registrar.AITranscriptionProvider`) (the register row's condition). The stubs go.

## Prior art

Searched laravel/go-framework on 2026-12-23 (`gh search issues --repo laravel/go-framework`, and the latest 100 issues and PRs by title) for "transcription", "transcribe", "custom provider", "RegisterService": nothing about registering a non-text provider. The open issues seen (#856, #858, #828) are about failover mid-stream, errors over HTTP 200 and `ProviderOptions` in the OpenAI-compatible provider: different topics. Repeat before posting.

## Not verified

- Only the Registrar route and `ai.CustomService` were run with a stand-in provider; no real inference.
- That the maintainers want a package to register non-text providers; the design is theirs.
- `aitest.FakeTranscriptions` was read, not run, against a registered provider.
- Anything after v0.5.0 beyond the spot-read of `0.x` (`Registrar.AIProvider` still typed `ai.TextProvider` at `99b8eeb`).
