# laravel-go: the transcription response has no field for the language

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "The transcription response of `laravel-rust` and of `go.laravel.com/ai` has no language field". Post to: an issue on [laravel/go-framework](https://github.com/laravel/go-framework/issues) (issues enabled, discussions disabled; its `CONTRIBUTING.md` takes no outside pull requests, every change starts as an issue, and asks for steps to reproduce, expected and actual, and the `go.laravel.com` and Go versions). Findings: [#65](https://github.com/sussurrante/whisper/issues/65), [`docs/planning/research/laravel-go-extension-point.md`](../planning/research/laravel-go-extension-point.md) (section 2, Language); prototype `docs/planning/prototypes/laravel-go-extension-point/`.

## Title (suggestion)

None of `TranscriptionResponse`, `TranscriptionProviderResponse`, `TranscriptionSegment` and `TranscriptionUsage` can carry a language, so a provider that detects one has nowhere to put it.

## Summary

`.Language("it")` is a hint on the request (`""` means detect). When it is left out and the provider detects the language, none of the response types has a field for the answer, and `Usage` is token counters plus `AudioSeconds`. The `TranscriptionGenerated` event carries `Provider`, `Model`, `SegmentCount`, `Usage` and `Duration`, no language either. This is the same gap as laravel/ai's [#1320](https://github.com/laravel/ai/issues/1320) (draft [`laravel-ai-transcription-response-language.md`](laravel-ai-transcription-response-language.md)) and as laravel-rust's ([`laravel-rust-transcription-response-language.md`](laravel-rust-transcription-response-language.md)).

## What is true (go.laravel.com v0.5.0)

Versions: `go.laravel.com` **v0.5.0** (tag object `1a11404c6f7a053b99efbf259c02f9d7d99c982c`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`, 2026-12-22; the module proxy serves the same commit), Go 1.27.1, Linux. v0.5.0 is the latest tag (`go list -m -versions go.laravel.com`, 2026-12-23). The default branch `0.x` was at `99b8eeb` on 2026-12-23, 25 commits past the tag and touching `ai/` and `laravel.go`; the lines cited here were spot-read there where noted and look the same, but nothing was re-run against `0.x`.

- `TranscriptionResponse` (`ai/transcription.go:32`): `Text`, `Segments`, `Provider`, `Model`, `Usage`; `TranscriptionProviderResponse` (`:54`): `Text`, `Segments`, `Usage`, `Model`; `TranscriptionSegment` (`:15`): `Text`, `Speaker`, `StartSeconds`, `EndSeconds`; `TranscriptionUsage`: the token counts and `AudioSeconds *float64`. The prototype's tripwire `TestResponseHasNoLanguageField` fails the day a field with "lang" in it appears.
- The type-level fact is all this draft claims: unlike the Rust report, no server reply was parsed here, because no built-in parser was driven.

## Reproduction

Printing the response types shows their fields.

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
	"fmt"
	"testing"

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

// 5. Language: nowhere in the response types.
func TestLanguage(t *testing.T) {
	for _, v := range []any{ai.TranscriptionResponse{}, ai.TranscriptionProviderResponse{}, ai.TranscriptionSegment{}, ai.TranscriptionUsage{}} {
		fmt.Printf("%T: %+v\n", v, v)
	}
}
```

Output (`go test -count=1 -v`, reproduced 2026-12-23):

```text
ai.TranscriptionResponse: {Text: Segments:[] Usage:{Usage:{InputTokens:0 OutputTokens:0 CacheReadTokens:0 CacheWriteTokens:0 ReasoningTokens:0} AudioSeconds:<nil>} Provider: Model:}
ai.TranscriptionProviderResponse: {Text: Segments:[] Usage:{Usage:{InputTokens:0 OutputTokens:0 CacheReadTokens:0 CacheWriteTokens:0 ReasoningTokens:0} AudioSeconds:<nil>} Model:}
ai.TranscriptionSegment: {Text: Speaker: StartSeconds:0 EndSeconds:0}
ai.TranscriptionUsage: {Usage:{InputTokens:0 OutputTokens:0 CacheReadTokens:0 CacheWriteTokens:0 ReasoningTokens:0} AudioSeconds:<nil>}
```

No field holds a language.

## What would help (the maintainer's call; shapes, not a demand)

A `Language string` (empty when unknown) on `TranscriptionProviderResponse` and `TranscriptionResponse`; adding a field to these structs is source-compatible for code that builds them with field names.

## What we do meanwhile (planned, nothing shipped; [#67](https://github.com/sussurrante/whisper/issues/67))

The Laravel Go provider drops `language`, `detected_language` and the probability and sends callers who need them to the Go language package ([ADR 0012](../adr/0012-rust-go-and-laravel-rust-go-providers.md)).

## What would let us remove the workaround

The response carries a language (the register row's condition). The provider fills it and the docs line goes.

## Prior art

Searched laravel/go-framework on 2026-12-23 (`gh search issues --repo laravel/go-framework`, and the latest 100 issues and PRs by title) for "transcription", "language", "detected language": nothing about a language on a transcription response. Repeat before posting.

## Not verified

- What any provider's API returns; not claimed. Whether the built-in OpenAI provider's parser drops a `language` key was not run.
- Anything after v0.5.0 beyond the spot-read of `0.x`.
