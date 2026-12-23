# laravel-go: the transcription `Timeout` defaults to 120 s, is never applied to the context, and a default can't be told from an explicit 120 s

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`go.laravel.com/ai` hands a transcription provider a `Timeout` value that defaults to 120 s". Post to: an issue on [laravel/go-framework](https://github.com/laravel/go-framework/issues) (issues enabled, discussions disabled; its `CONTRIBUTING.md` takes no outside pull requests, every change starts as an issue, and asks for steps to reproduce, expected and actual, and the `go.laravel.com` and Go versions). Findings: [#65](https://github.com/sussurrante/whisper/issues/65), [`docs/planning/research/laravel-go-extension-point.md`](../planning/research/laravel-go-extension-point.md) (section 3); prototype `docs/planning/prototypes/laravel-go-extension-point/`.

## Title (suggestion)

`TranscriptionRequest.Timeout` is 120 s unless set, `Run` never puts it on the context, and a provider cannot tell the default from `.Timeout(120*time.Second)`.

## Summary

A transcription provider receives `req.Timeout` as a plain `time.Duration`. It is `120 * time.Second` when the caller set nothing, and `Run` does not apply it to the provider's context: the framework's own HTTP providers apply it themselves (`context.WithTimeout` when `timeout > 0`), a custom provider that ignores it is never cut off. Because the request carries a value and no "was set" flag, a provider that wants a different default (a local engine whose time depends on the recording's length) cannot tell "not set" from an explicit 120 s. Only `0` is a clean "no limit". This is the same shape as laravel/ai's fixed 30 s, [laravel/ai#1319](https://github.com/laravel/ai/issues/1319).

## What is true (go.laravel.com v0.5.0)

Versions: `go.laravel.com` **v0.5.0** (tag object `1a11404c6f7a053b99efbf259c02f9d7d99c982c`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`, 2026-12-22; the module proxy serves the same commit), Go 1.27.1, Linux. v0.5.0 is the latest tag (`go list -m -versions go.laravel.com`, 2026-12-23). The default branch `0.x` was at `99b8eeb` on 2026-12-23, 25 commits past the tag and touching `ai/` and `laravel.go`; the lines cited here were spot-read there where noted and look the same, but nothing was re-run against `0.x`.

- `Transcribe(audio)` builds the pending call with `timeout: 120 * time.Second` (`ai/transcription.go:91`); `.Timeout(d)` replaces it; the value is copied to `TranscriptionRequest.Timeout` (`:42`).
- `Run` passes the caller's `ctx` plus a tracing span to the provider (`:221`, `:239`) and does not derive a deadline from `Timeout`. The built-in HTTP providers apply it with `context.WithTimeout` when `timeout > 0` (`ai/provider_http.go:24`, `:87`), so `Timeout(0)` means none for them.
- Prototype assertions (`TestTimeoutIsAdvisoryAndCtxIsTheCallers`): a stand-in provider that sleeps 150 ms and ignores a 30 ms `Timeout` completes normally; `Timeout(0)` arrives as 0; the default and an explicit 120 s arrive identically; a caller's deadline and an already-cancelled ctx pass through unchanged.

## Reproduction

A transcription-only stand-in provider records the request and the context it receives, for no `Timeout`, `Timeout(120s)` and `Timeout(0)`.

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

// 2. Timeout: a value that defaults to 120 s, never applied to ctx.
func TestTimeout(t *testing.T) {
	w := &whisper{}
	ctx := app(t, nil, laravel.Options{})
	run := func(b *ai.PendingTranscription) { _, _ = b.Provider(ai.CustomService("whisper", w)).Run(ctx) }
	run(ai.Transcribe(clip()))
	run(ai.Transcribe(clip()).Timeout(120 * time.Second))
	run(ai.Transcribe(clip()).Timeout(0))
	for i, name := range []string{"no Timeout()", "Timeout(120s)", "Timeout(0)"} {
		_, hasDeadline := w.ctxs[i].Deadline()
		fmt.Printf("%-14s req.Timeout=%-5v ctx has a deadline: %v\n", name, w.seen[i].Timeout, hasDeadline)
	}
}
```

Output (`go test -count=1 -v`, reproduced 2026-12-23):

```text
no Timeout()   req.Timeout=2m0s  ctx has a deadline: false
Timeout(120s)  req.Timeout=2m0s  ctx has a deadline: false
Timeout(0)     req.Timeout=0s    ctx has a deadline: false
```

The first two lines are identical, and no line shows a deadline on the context.

## What would help (the maintainer's call; shapes, not a demand)

Either make the timeout optional on the request (a pointer, or "zero means the provider's default" with the framework's 120 s moved to the built-in providers), or apply it to the context in `Run`; the second would also stop custom providers from needing to know. Which one fits the SDK is theirs to say.

## What we do meanwhile (planned, nothing shipped; [#67](https://github.com/sussurrante/whisper/issues/67))

The Laravel Go provider applies the request timeout itself, treats 120 s as unset like [ADR 0009](../adr/0009-laravel-provider-timeout-and-failover-semantics.md) treats 30 s (so an explicit 120 s is lost), and `0` as no limit.

## What would let us remove the workaround

The request carries an optional timeout (a pointer, or a zero default) (the register row's condition). The 120 s special case goes.

## Prior art

Searched laravel/go-framework on 2026-12-23 (`gh search issues --repo laravel/go-framework`, and the latest 100 issues and PRs by title) for "timeout", "Timeout default", "transcription": nothing about the transcription timeout. Repeat before posting.

## Not verified

- The built-in providers' use of `Timeout` was read in `provider_http.go`, not run; only OpenAI's `Transcribe` and the shared HTTP helper were read, not the Gemini, ElevenLabs or Laravel Cloud media providers.
- Behaviour of image or other media requests' timeouts.
- Anything after v0.5.0 beyond the spot-read of `0.x`.
