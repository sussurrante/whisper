// Package whispertest is a fake of the whisper package's Transcriber, for tests of code that
// transcribes: it answers from a queue you set up, records the calls, and needs no Native core, model
// or audio file.
package whispertest

import (
	"context"
	"fmt"
	"sync"

	whisper "github.com/sussurrante/whisper-go"
)

// Call is one recorded call of Transcribe.
type Call struct {
	Audio   whisper.Audio
	Options whisper.Options
}

// FakeTranscriber is a whisper.Transcriber that answers from an ordered queue. It is safe for
// concurrent use. It does not fake Models or Core.
type FakeTranscriber struct {
	mu    sync.Mutex
	queue []any
	calls []Call
}

var _ whisper.Transcriber = (*FakeTranscriber)(nil)

// New makes a fake with the given responses queued; see Queue.
func New(responses ...any) *FakeTranscriber {
	f := &FakeTranscriber{}
	f.Queue(responses...)
	return f
}

// Queue appends responses, each used by one call, in order: a *whisper.Transcript is returned, an
// error is returned as the failure (use whisper.NewError for a category), and a
// func(context.Context, whisper.Audio, whisper.Options) (*whisper.Transcript, error) is called. Anything
// else panics: it is a mistake in the test.
func (f *FakeTranscriber) Queue(responses ...any) {
	for _, r := range responses {
		switch r.(type) {
		case *whisper.Transcript, error, func(context.Context, whisper.Audio, whisper.Options) (*whisper.Transcript, error):
		default:
			panic(fmt.Sprintf("whispertest: cannot queue a %T (want *whisper.Transcript, error or a func)", r))
		}
	}
	f.mu.Lock()
	defer f.mu.Unlock()
	f.queue = append(f.queue, responses...)
}

// Transcribe records the call and answers with the next queued response. With the queue empty it
// returns a default Transcript: empty text, language "en", no segments (an empty, not nil, slice). A
// context that has ended returns the Timeout or Aborted error a real call would, without using up a
// response.
func (f *FakeTranscriber) Transcribe(ctx context.Context, audio whisper.Audio, opts whisper.Options) (*whisper.Transcript, error) {
	f.mu.Lock()
	f.calls = append(f.calls, Call{Audio: audio, Options: opts})
	if err := ctx.Err(); err != nil {
		f.mu.Unlock()
		return nil, whisper.ContextError(err)
	}
	var next any
	if len(f.queue) > 0 {
		next, f.queue = f.queue[0], f.queue[1:]
	}
	f.mu.Unlock()
	switch r := next.(type) {
	case *whisper.Transcript:
		return r, nil
	case error:
		return nil, r
	case func(context.Context, whisper.Audio, whisper.Options) (*whisper.Transcript, error):
		return r(ctx, audio, opts)
	}
	return &whisper.Transcript{Language: "en", Segments: []whisper.Segment{}}, nil
}

// Calls returns the calls so far, in order. The slice is a copy.
func (f *FakeTranscriber) Calls() []Call {
	f.mu.Lock()
	defer f.mu.Unlock()
	return append([]Call(nil), f.calls...)
}
