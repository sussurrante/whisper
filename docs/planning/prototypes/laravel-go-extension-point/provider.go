// Package spike is a throwaway prototype for ticket #65 (never promoted to
// production code, AGENTS.md "Assets"). Every provider here is a stand-in: it
// returns canned text and runs no inference.
package spike

import (
	"context"
	"sync"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/ai"
)

// Call is what a provider saw: the request, and what its ctx carried.
type Call struct {
	Req         ai.TranscriptionRequest
	HasDeadline bool
	Deadline    time.Time
	CtxErr      error
}

// Recorder keeps the calls a provider received.
type Recorder struct {
	mu    sync.Mutex
	calls []Call
}

func (r *Recorder) add(c Call) {
	r.mu.Lock()
	r.calls = append(r.calls, c)
	r.mu.Unlock()
}

// Calls returns a copy of the recorded calls.
func (r *Recorder) Calls() []Call {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]Call(nil), r.calls...)
}

// Fake is a transcription-only provider (no TextProvider methods).
type Fake struct {
	Rec *Recorder
	// ProviderName is returned by Name(); it need not equal the registered key.
	ProviderName string
	// Do, when set, runs instead of the canned answer.
	Do func(ctx context.Context, req ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error)
}

func (f *Fake) Name() string                      { return f.ProviderName }
func (f *Fake) DefaultTranscriptionModel() string { return "fake-base" }

func (f *Fake) Transcribe(ctx context.Context, req ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
	dl, ok := ctx.Deadline()
	if f.Rec != nil {
		f.Rec.add(Call{Req: req, HasDeadline: ok, Deadline: dl, CtxErr: ctx.Err()})
	}
	if f.Do != nil {
		return f.Do(ctx, req)
	}
	return &ai.TranscriptionProviderResponse{
		Text:     "canned transcript",
		Segments: []ai.TranscriptionSegment{{Text: "canned transcript", EndSeconds: 1}},
	}, nil
}

// FakeWithText is a Fake that also satisfies ai.TextProvider with stubs, which
// is the only way to hand a transcription provider to Registrar.AIProvider or
// Options.AIProviders (their parameter type is ai.TextProvider).
type FakeWithText struct{ Fake }

func (f *FakeWithText) DefaultModel(ai.Model) string { return "unsupported" }

func (f *FakeWithText) GenerateText(context.Context, ai.TextRequest) (ai.TextStep, error) {
	return ai.TextStep{}, ErrNoText
}

func (f *FakeWithText) StreamText(context.Context, ai.TextRequest) iter2 {
	return func(yield func(ai.StreamChunk, error) bool) { yield(ai.StreamChunk{}, ErrNoText) }
}

// Package registers a FakeWithText through the Registrar, as a Laravel Go
// provider package would.
type Package struct{ Provider ai.TextProvider }

func (p Package) Register(app *laravel.Registrar) error {
	app.AIProvider("whisper", p.Provider)
	return nil
}
