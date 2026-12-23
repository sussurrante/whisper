package whispertest_test

import (
	"context"
	"errors"
	"sync"
	"testing"
	"time"

	whisper "github.com/sussurrante/whisper-go"
	"github.com/sussurrante/whisper-go/whispertest"
)

// A function that takes a Transcriber is tested with the fake, through the interface alone.
func describe(ctx context.Context, t whisper.Transcriber, path string) (string, error) {
	tr, err := t.Transcribe(ctx, whisper.File(path), whisper.Options{Language: "en"})
	if err != nil {
		return "", err
	}
	return tr.Text, nil
}

func TestTheFakeAnswersFromAnOrderedQueue(t *testing.T) {
	boom := whisper.NewError(whisper.InferenceFailed, "boom")
	f := whispertest.New(
		&whisper.Transcript{Text: "first", Language: "en"},
		boom,
		func(ctx context.Context, a whisper.Audio, o whisper.Options) (*whisper.Transcript, error) {
			return &whisper.Transcript{Text: "from " + a.Path() + " in " + o.Language}, nil
		},
	)
	var _ whisper.Transcriber = f
	ctx := context.Background()
	if got, err := describe(ctx, f, "a.wav"); got != "first" || err != nil {
		t.Errorf("%q %v", got, err)
	}
	if _, err := describe(ctx, f, "b.wav"); !errors.Is(err, whisper.InferenceFailed) || !errors.Is(err, whisper.GroupRunOutcome) {
		t.Errorf("%v", err)
	}
	if got, err := describe(ctx, f, "c.wav"); got != "from c.wav in en" || err != nil {
		t.Errorf("%q %v", got, err)
	}
	// The queue is empty: the default Transcript, with a Segments that is not nil.
	tr, err := f.Transcribe(ctx, whisper.File("d.wav"), whisper.Options{})
	if err != nil || tr.Text != "" || tr.Language != "en" || tr.Segments == nil || len(tr.Segments) != 0 {
		t.Errorf("%+v %v", tr, err)
	}
}

func TestTheFakeRecordsEveryCall(t *testing.T) {
	f := whispertest.New()
	f.Transcribe(context.Background(), whisper.File("a.wav"), whisper.Options{Threads: 3})
	f.Transcribe(context.Background(), whisper.Samples(make([]float32, 8)), whisper.Options{Prompt: "p"})
	calls := f.Calls()
	if len(calls) != 2 || calls[0].Audio.Path() != "a.wav" || calls[0].Options.Threads != 3 || calls[1].Audio.Kind() != whisper.AudioSamples || calls[1].Audio.Len() != 8 {
		t.Errorf("%+v", calls)
	}
	calls[0].Options.Threads = 99
	if f.Calls()[0].Options.Threads != 3 {
		t.Error("Calls hands out the fake's own slice")
	}
}

func TestTheFakeHonoursACancelledContextWithoutSpendingTheQueue(t *testing.T) {
	f := whispertest.New(&whisper.Transcript{Text: "kept"})
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := f.Transcribe(ctx, whisper.File("a.wav"), whisper.Options{}); !errors.Is(err, whisper.Aborted) || !errors.Is(err, context.Canceled) {
		t.Errorf("%v", err)
	}
	expired, cancel2 := context.WithDeadline(context.Background(), time.Now().Add(-time.Second))
	defer cancel2()
	if _, err := f.Transcribe(expired, whisper.File("a.wav"), whisper.Options{}); !errors.Is(err, whisper.Timeout) || !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("%v", err)
	}
	if got, _ := describe(context.Background(), f, "a.wav"); got != "kept" {
		t.Errorf("the queue was spent by a cancelled call: %q", got)
	}
}

func TestTheFakeIsSafeForConcurrentUse(t *testing.T) {
	f := whispertest.New()
	var wg sync.WaitGroup
	for range 32 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			f.Queue(&whisper.Transcript{Text: "x"})
			f.Transcribe(context.Background(), whisper.File("a.wav"), whisper.Options{})
			f.Calls()
		}()
	}
	wg.Wait()
	if len(f.Calls()) != 32 {
		t.Errorf("%d calls", len(f.Calls()))
	}
}

func TestQueueingSomethingElseIsAProgrammingError(t *testing.T) {
	defer func() {
		if recover() == nil {
			t.Error("no panic")
		}
	}()
	whispertest.New("a string")
}
