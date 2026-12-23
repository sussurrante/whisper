# laravel-go: failover only recognises the SDK's concrete error types, so a custom provider can't say its error is failoverable, and a timeout never fails over

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`go.laravel.com/ai` fails over to the next provider only for concrete SDK error types". Post to: an issue on [laravel/go-framework](https://github.com/laravel/go-framework/issues) (issues enabled, discussions disabled; its `CONTRIBUTING.md` takes no outside pull requests, every change starts as an issue, and asks for steps to reproduce, expected and actual, and the `go.laravel.com` and Go versions). Findings: [#65](https://github.com/sussurrante/whisper/issues/65), [`docs/planning/research/laravel-go-extension-point.md`](../planning/research/laravel-go-extension-point.md) (section 3); prototype `docs/planning/prototypes/laravel-go-extension-point/`.

## Title (suggestion)

A transcription failover chain moves on only for the SDK's concrete error types; there is no interface a custom error can implement, and a timeout (`ai.ErrCancelled`, `context.DeadlineExceeded`) stops the chain.

## Summary

`isFailoverEligible` checks the error with `errors.As` against `*RateLimitedError`, `*OverloadedError`, `*InsufficientCreditsError` and `*ProviderError` (retryable, or status 408, 429 or 5xx). A provider written outside the SDK cannot say "this error is failoverable" except by wrapping it in `&ai.ProviderError{Retryable: true, Err: e}` or by giving it an `As` method that fills one of those pointers. Both work (the prototype asserts them), so this is a missing interface more than a hard block. Separately, a timeout does not fail over: what the built-in providers return when their own timeout or the caller's context ends the call is `ErrCancelled`, which is not eligible, and neither are `context.DeadlineExceeded` and `context.Canceled`. Whether a provider timeout should fail over is theirs to decide; PHP's laravel/ai has a `FailoverableException` for custom exceptions.

## What is true (go.laravel.com v0.5.0)

Versions: `go.laravel.com` **v0.5.0** (tag object `1a11404c6f7a053b99efbf259c02f9d7d99c982c`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`, 2026-12-22; the module proxy serves the same commit), Go 1.27.1, Linux. v0.5.0 is the latest tag (`go list -m -versions go.laravel.com`, 2026-12-23). The default branch `0.x` was at `99b8eeb` on 2026-12-23, 25 commits past the tag and touching `ai/` and `laravel.go`; the lines cited here were spot-read there where noted and look the same, but nothing was re-run against `0.x`.

- `isFailoverEligible` is `ai/errors.go:209-236`; the chain moves to a candidate only if the current one is not the last (`ai/transcription.go:251`) and the error is eligible.
- The prototype asserts 21 cases (`TestFailoverEligibility`, all pass): `RateLimitedError` (unless `Permanent`), `OverloadedError`, `InsufficientCreditsError`, `ProviderError` with `Retryable` or status 408, 429, 500, 503 are eligible, also when wrapped with `%w`; a `ProviderError` with status 400, 404 or none, `UnsupportedAttachmentError`, `ErrCancelled`, `context.DeadlineExceeded`, `context.Canceled`, any plain error and an own error type are not.
- Connection errors of the built-in providers do fail over: after `client.Do` fails they return `ProviderError{Retryable: true}` unless `ctx.Err() != nil` (`ai/provider_http.go:45-55`, `:104-114`; read, not run).
- In the same branch, when `ctx.Err() != nil` (the built-in's own `context.WithTimeout` expiring, or the caller's context ending) they return `fmt.Errorf("%w: %v", ErrCancelled, ctx.Err())` (`:47-49`, `:106-108`). That was read in the source, not driven by a test against a built-in; the output below drives `ErrCancelled` itself from a stand-in provider.

## Reproduction

Four stand-in providers fail in turn as the first of a two-provider chain; the second provider is a healthy one. The output shows which providers ran.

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

// 3. Failover: which provider errors let the next provider run.
type busy struct{}

func (busy) Error() string { return "model busy" }

func TestFailover(t *testing.T) {
	cases := []struct {
		name string
		err  error
	}{
		{"*ai.ProviderError{Retryable: true}", &ai.ProviderError{Provider: "a", Retryable: true}},
		{"ai.ErrCancelled (a timeout)", fmt.Errorf("%w: %v", ai.ErrCancelled, context.DeadlineExceeded)},
		{"context.DeadlineExceeded", context.DeadlineExceeded},
		{"own error type", busy{}},
	}
	for _, c := range cases {
		ctx := app(t, nil, laravel.Options{})
		var ran []string
		mk := func(name string, err error) ai.ProviderTarget {
			return ai.CustomService(name, &whisper{do: func(context.Context, ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
				ran = append(ran, name)
				if err != nil {
					return nil, err
				}
				return &ai.TranscriptionProviderResponse{Text: name}, nil
			}})
		}
		_, err := ai.Transcribe(clip()).Failover(mk("a", c.err), mk("b", nil)).Run(ctx)
		fmt.Printf("%-38s providers run: %v, error: %v\n", c.name, ran, err)
	}
}
```

Output (`go test -count=1 -v`, reproduced 2026-12-23):

```text
*ai.ProviderError{Retryable: true}     providers run: [a b], error: <nil>
ai.ErrCancelled (a timeout)            providers run: [a], error: ai: cancelled: context deadline exceeded
context.DeadlineExceeded               providers run: [a], error: context deadline exceeded
own error type                         providers run: [a], error: model busy
```

Expected by a provider author who wants its timeout or its own error to fail over: `[a b]` for the last three lines. Actual: the chain stops at `a`.

## What would help (the maintainer's call; shapes, not a demand)

An interface the SDK checks with `errors.As` (for example `interface{ Failoverable() bool }`), and a decision whether a provider timeout should be eligible. The second may be intentional.

## What we do meanwhile (planned, nothing shipped; [#67](https://github.com/sussurrante/whisper/issues/67))

The Laravel Go provider wraps each failoverable category, a Native core `timeout` included, in `&ai.ProviderError{Retryable: true, Err: e}` and returns the others unwrapped; a caller's own ctx cancellation is not wrapped.

## What would let us remove the workaround

The framework exposes a failoverable-error interface (like laravel/ai's `FailoverableException`), or fails over on a provider timeout (the register row's condition). The wrapping goes.

## Prior art

Searched laravel/go-framework on 2026-12-23 (`gh search issues --repo laravel/go-framework`, and the latest 100 issues and PRs by title) for "failover", "timeout", "Retryable": nothing about custom errors or timeouts. #856 (open) is about mid-stream failover after bytes were streamed, a different problem. Repeat before posting.

## Not verified

- Only transcription failover was driven, with stand-in providers. Whether text, embedding and image failover share `isFailoverEligible` was not checked.
- What each built-in provider returns on timeout is read, not run.
- Anything after v0.5.0 beyond the spot-read of `0.x` (`isFailoverEligible` unchanged at `99b8eeb`).
