# laravel-go: transcription audio is read whole into memory and base64-encoded before the provider runs, and there is no exported decoder

> **Draft for the maintainer to rewrite and post** (ADR 0001, ADR 0011, hard rule 5: Laravel's repositories get reports written by the maintainer; an agent never posts). Facts, references and a reproduction are below; the wording is the maintainer's. Nothing here has been posted.

Status: **not posted.** Register row: [`docs/upstream.md`](../upstream.md), "`go.laravel.com/ai` reads a path, storage or upload audio whole into memory". Post to: an issue on [laravel/go-framework](https://github.com/laravel/go-framework/issues) (issues enabled, discussions disabled; its `CONTRIBUTING.md` takes no outside pull requests, every change starts as an issue, and asks for steps to reproduce, expected and actual, and the `go.laravel.com` and Go versions). Findings: [#65](https://github.com/sussurrante/whisper/issues/65), [`docs/planning/research/laravel-go-extension-point.md`](../planning/research/laravel-go-extension-point.md) (section 2, Audio); prototype `docs/planning/prototypes/laravel-go-extension-point/`.

## Title (suggestion)

A provider receives a file's audio as one base64 string in `Attachment.Data`, with no reader, no local path it can trust and no exported helper to decode it.

## Summary

`Run` resolves the audio attachment before calling the provider: a file path, a storage file or an upload is read whole and base64-encoded into `Attachment.Data` (`Kind` becomes `base64`). A provider that hands the bytes to a native library must decode the string itself, because the decoder (`resolvedAttachmentBytes`) is unexported; it cannot open `Path`, because for storage and uploads `Kind` is `base64` as well and `Path` is a disk-relative path rather than a local one; and a remote URL is not resolved at all (it arrives with `Kind: url`). For a long recording that is the file, plus its base64 copy (about 4/3 of the size), plus the decoded bytes, held at once before the engine starts (the last copy is an inference from `resolvedAttachmentBytes`, not measured).

## What is true (go.laravel.com v0.5.0)

Versions: `go.laravel.com` **v0.5.0** (tag object `1a11404c6f7a053b99efbf259c02f9d7d99c982c`, commit `3d3bdf82ab65f12043e4e67ca4ea929e4edaf9aa`, 2026-12-22; the module proxy serves the same commit), Go 1.27.1, Linux. v0.5.0 is the latest tag (`go list -m -versions go.laravel.com`, 2026-12-23). The default branch `0.x` was at `99b8eeb` on 2026-12-23, 25 commits past the tag and touching `ai/` and `laravel.go`; the lines cited here were spot-read there where noted and look the same, but nothing was re-run against `0.x`.

- `Run` calls `audio.resolve(ctx, reg.basePath)` (`ai/transcription.go:185`); for a path, `Kind` becomes `AttachmentBase64` and `Data` the base64 of the whole file (`ai/message.go:304`, `:319`, `:340` for path, storage and upload), `MediaType` is guessed from the extension, and `Path` stays on the struct.
- `resolvedAttachmentBytes` (`ai/media.go:251`) decodes `Data`; it is unexported.
- `FromURL` reaches the provider unresolved (`Kind url`, `Data` empty, `URL` set).
- Measured below: a 1,000,000-byte file arrives as 1,333,336 bytes of base64 in `Data`.
- Run by the prototype: the path and URL cases (`TestPackageRegistersNamedProviderSelectedByEnv`, `TestURLAudioIsNotResolved`). Read in the source only: the storage and upload cases and that `Path` is disk-relative for storage.

## Reproduction

A stand-in provider records the attachment it receives for a local file and for a URL.

```sh
mkdir repro && cd repro
cat > go.mod <<'EOF'
module example.invalid/repro

go 1.27

require go.laravel.com v0.5.0
EOF
mkdir testdata && head -c 1000000 /dev/zero > testdata/clip.wav   # a fake 1 MB "recording"; the provider here is a stand-in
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

// 4. Audio: what the provider receives.
func TestAudio(t *testing.T) {
	w := &whisper{}
	ctx := app(t, nil, laravel.Options{})
	_, _ = ai.Transcribe(ai.FromPath("testdata/clip.wav")).Provider(ai.CustomService("whisper", w)).Run(ctx)
	_, _ = ai.Transcribe(ai.FromURL("https://example.invalid/a.mp3", "audio/mpeg")).Provider(ai.CustomService("whisper", w)).Run(ctx)
	for _, r := range w.seen {
		a := r.Audio
		fmt.Printf("kind=%s data bytes=%d (base64) path=%q url=%q\n", a.Kind, len(a.Data), a.Path, a.URL)
	}
}
```

Output (`go test -count=1 -v`, reproduced 2026-12-23):

```text
kind=base64 data bytes=1333336 (base64) path="testdata/clip.wav" url=""
kind=url data bytes=0 (base64) path="" url="https://example.invalid/a.mp3"
```



## What would help (the maintainer's call; shapes, not a demand)

Give the provider a way to read the audio without the base64 string: an `io.ReadCloser`/`Bytes()` accessor on the resolved attachment, a local path when there is one, or at least an exported decoder for `Data`. Not a request to change how the built-in HTTP providers work.

## What we do meanwhile (planned, nothing shipped; [#67](https://github.com/sussurrante/whisper/issues/67))

The Laravel Go provider always decodes `Data` itself (`Kind` is `base64` for path, storage and upload alike, so `Path` cannot be trusted as local), and refuses a URL attachment with `ai.UnsupportedAttachmentError`.

## What would let us remove the workaround

The attachment offers a reader or a local path to the provider (the register row's condition). The decoding and the extra copies go.

## Prior art

Searched laravel/go-framework on 2026-12-23 (`gh search issues --repo laravel/go-framework`, and the latest 100 issues and PRs by title) for "attachment", "base64", "audio", "transcription": nothing about transcription audio (#411, closed, is about `httpclient.Attach` with a missing file: different). Repeat before posting.

## Not verified

- The memory cost beyond the base64 string was not measured; the count of copies is an inference.
- The storage and upload resolution was read, not run.
- Whether the maintainers see the base64 hand-over as intended for provider authors.
- Anything after v0.5.0 beyond the spot-read of `0.x`.
