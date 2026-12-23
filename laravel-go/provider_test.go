package laravelwhisper_test

import (
	"context"
	"encoding/json"
	"errors"
	"go.laravel.com/aitest"
	"os"
	"path/filepath"
	"testing"
	"time"

	whisper "github.com/sussurrante/whisper-go"
	"github.com/sussurrante/whisper-go/whispertest"
	laravel "go.laravel.com"
	"go.laravel.com/ai"
	"go.laravel.com/laraveltest"

	laravelwhisper "github.com/sussurrante/whisper-laravel-go"
)

// seen is what the language package's Transcriber was handed.
type seen struct {
	model    string
	deadline time.Time
	hasDL    bool
	audio    whisper.Audio
	opts     whisper.Options
}

// fakeLoader answers every model from one fake and records what each call saw.
func fakeLoader(answers ...any) (laravelwhisper.Option, *[]seen, *[]string) {
	var calls []seen
	var loaded []string
	fake := whispertest.New()
	for _, a := range answers {
		if f, ok := a.(func(context.Context, whisper.Audio, whisper.Options) (*whisper.Transcript, error)); ok {
			fake.Queue(f)
		} else {
			fake.Queue(a)
		}
	}
	opt := laravelwhisper.WithLoader(func(model string) (whisper.Transcriber, error) {
		loaded = append(loaded, model)
		return recorder{fake, model, &calls}, nil
	})
	return opt, &calls, &loaded
}

type recorder struct {
	inner *whispertest.FakeTranscriber
	model string
	calls *[]seen
}

func (r recorder) Transcribe(ctx context.Context, a whisper.Audio, o whisper.Options) (*whisper.Transcript, error) {
	dl, ok := ctx.Deadline()
	*r.calls = append(*r.calls, seen{r.model, dl, ok, a, o})
	return r.inner.Transcribe(ctx, a, o)
}

func app(t *testing.T, env map[string]string, p *laravelwhisper.Provider) *laraveltest.Client {
	t.Helper()
	t.Cleanup(func() { _ = p.Close() })
	return laraveltest.New(t, laravel.Options{Packages: []laravel.Package{p}}, laraveltest.Env(env))
}

func wav() ai.Attachment { return ai.FromBytes([]byte("RIFFfake"), "audio/wav") }

func transcript(text string) *whisper.Transcript {
	return &whisper.Transcript{Text: text, Language: "it", LanguageProbability: .9, Duration: 3 * time.Second,
		Segments: []whisper.Segment{{Start: 0, End: 1500 * time.Millisecond, Text: text}}}
}

// AI_TRANSCRIPTION_PROVIDER=whisper selects the provider; the response carries what the framework can hold.
func TestEnvSelectsWhisperByName(t *testing.T) {
	opt, calls, loaded := fakeLoader(transcript("ciao"))
	p := laravelwhisper.New(opt)
	c := app(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"}, p)

	res, err := ai.Transcribe(wav()).Language("it").Run(c.Context())
	if err != nil {
		t.Fatalf("Run: %v", err)
	}
	if res.Text != "ciao" || res.Provider != "whisper" || res.Model == "" {
		t.Fatalf("response = %+v", res)
	}
	if len(res.Segments) != 1 || res.Segments[0].EndSeconds != 1.5 || res.Segments[0].Speaker != "" {
		t.Errorf("segments = %+v", res.Segments)
	}
	if res.Usage.AudioSeconds == nil || *res.Usage.AudioSeconds != 3 {
		t.Errorf("usage = %+v", res.Usage)
	}
	if len(*loaded) != 1 || (*loaded)[0] != res.Model || (*calls)[0].opts.Language != "it" {
		t.Errorf("loaded %v, call %+v", *loaded, (*calls)[0])
	}
}

func run(t *testing.T, c *laraveltest.Client, b *ai.PendingTranscription) (*ai.TranscriptionResponse, error) {
	t.Helper()
	return b.Run(c.Context())
}

// Every category of the specification is decided as ADR 0009 says, and the error reaches the caller
// as the framework needs it: failoverable ones as a Retryable ProviderError that still holds the
// language package's error, the others untouched.
func TestEveryCategoryIsMappedAsADR0009Says(t *testing.T) {
	spec, err := os.ReadFile("../spec/errors.json")
	if err != nil {
		t.Skipf("no specification next to the module (a split checkout): %v", err)
	}
	var doc struct {
		Categories []struct{ Code, Group string } `json:"categories"`
	}
	if err := json.Unmarshal(spec, &doc); err != nil {
		t.Fatal(err)
	}
	if len(doc.Categories) != 26 {
		t.Fatalf("the specification has %d categories, this test knows 26: decide the new ones", len(doc.Categories))
	}
	failsOver := map[string]bool{"audio_unsupported": true, "timeout": true, "core_crashed": true, "inference_failed": true, "internal": true}
	for _, c := range doc.Categories {
		want := failsOver[c.Code] || c.Group == "native_core" || c.Group == "model"
		t.Run(c.Code, func(t *testing.T) {
			cat := whisper.CategoryFromCode(c.Code)
			cause := whisper.NewError(cat, "boom")
			opt, _, _ := fakeLoader(cause)
			p := laravelwhisper.New(opt)
			cl := app(t, nil, p)
			_, err := run(t, cl, ai.Transcribe(wav()).Provider(ai.Provider("whisper")))
			var we *whisper.Error
			if !errors.As(err, &we) || we != cause {
				t.Fatalf("the language package's error is not reachable: %v", err)
			}
			var pe *ai.ProviderError
			wrapped := errors.As(err, &pe)
			if wrapped != want || (wrapped && (!pe.Retryable || pe.Code != c.Code || pe.Provider != "whisper")) {
				t.Errorf("wrapped = %v (%+v), want %v", wrapped, pe, want)
			}
			if laravelwhisper.FailsOver(cat) != want {
				t.Errorf("FailsOver = %v", !want)
			}
		})
	}
}

// A model that cannot be loaded is a model-group error and fails over; a load error is mapped like a run's.
func TestALoadFailureIsMappedToo(t *testing.T) {
	cause := whisper.NewError(whisper.ModelMissing, "no model")
	p := laravelwhisper.New(laravelwhisper.WithLoader(func(string) (whisper.Transcriber, error) { return nil, cause }))
	_, err := run(t, app(t, nil, p), ai.Transcribe(wav()).Provider(ai.Provider("whisper")))
	var pe *ai.ProviderError
	if !errors.As(err, &pe) || !pe.Retryable || !errors.Is(err, whisper.ModelMissing) {
		t.Fatalf("err = %v", err)
	}
}

// other is a stand-in for a hosted provider, recorded in order.
type other struct {
	name  string
	err   error
	order *[]string
}

func (o other) Name() string                      { return o.name }
func (o other) DefaultTranscriptionModel() string { return "x" }
func (o other) Transcribe(context.Context, ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
	*o.order = append(*o.order, o.name)
	if o.err != nil {
		return nil, o.err
	}
	return &ai.TranscriptionProviderResponse{Text: o.name}, nil
}

// Failover to Whisper: a hosted provider that is rate limited hands over to Whisper by name.
func TestFailoverToWhisper(t *testing.T) {
	var order []string
	opt, _, _ := fakeLoader(transcript("local"))
	c := app(t, nil, laravelwhisper.New(opt))
	hosted := ai.CustomService("hosted", other{"hosted", &ai.RateLimitedError{Provider: "hosted"}, &order})
	res, err := run(t, c, ai.Transcribe(wav()).Failover(hosted, ai.Provider("whisper")))
	if err != nil || res.Provider != "whisper" || res.Text != "local" || len(order) != 1 {
		t.Fatalf("res=%+v err=%v order=%v", res, err, order)
	}
}

// Failover from Whisper: a failoverable category runs the next provider; a non-failoverable one stops the chain.
func TestFailoverFromWhisper(t *testing.T) {
	for _, tc := range []struct {
		cat  whisper.Category
		next bool
	}{{whisper.ModelMissing, true}, {whisper.Timeout, true}, {whisper.AudioCorrupt, false}, {whisper.InvalidOptions, false}} {
		t.Run(string(tc.cat), func(t *testing.T) {
			var order []string
			opt, _, _ := fakeLoader(whisper.NewError(tc.cat, "x"))
			c := app(t, nil, laravelwhisper.New(opt))
			hosted := ai.CustomService("hosted", other{"hosted", nil, &order})
			res, err := run(t, c, ai.Transcribe(wav()).Failover(ai.Provider("whisper"), hosted))
			if tc.next && (err != nil || res.Text != "hosted") {
				t.Fatalf("want the hosted provider to run: res=%+v err=%v", res, err)
			}
			if !tc.next && (err == nil || len(order) != 0 || !errors.Is(err, tc.cat)) {
				t.Fatalf("want the chain to stop: res=%+v err=%v order=%v", res, err, order)
			}
		})
	}
}

// diarize is refused, and the refusal fails over so a diarizing provider listed after Whisper gets the call.
func TestDiarizeIsRefusedAndFailsOver(t *testing.T) {
	var order []string
	opt, calls, _ := fakeLoader()
	c := app(t, nil, laravelwhisper.New(opt))
	res, err := run(t, c, ai.Transcribe(wav()).Diarize().Failover(ai.Provider("whisper"), ai.CustomService("d", other{"d", nil, &order})))
	if err != nil || res.Text != "d" || len(*calls) != 0 {
		t.Fatalf("res=%+v err=%v calls=%d", res, err, len(*calls))
	}
	_, err = run(t, c, ai.Transcribe(wav()).Diarize().Provider(ai.Provider("whisper")))
	if !errors.Is(err, whisper.InvalidOptions) {
		t.Fatalf("err = %v", err)
	}
}

// The request timeout: 0 is no limit, the framework's 120 s default counts as unset, anything else is a deadline.
func TestRequestTimeoutRule(t *testing.T) {
	for _, tc := range []struct {
		name string
		set  func(*ai.PendingTranscription) *ai.PendingTranscription
		want bool
	}{
		{"default", func(b *ai.PendingTranscription) *ai.PendingTranscription { return b }, false},
		{"explicit 120 s is lost", func(b *ai.PendingTranscription) *ai.PendingTranscription { return b.Timeout(120 * time.Second) }, false},
		{"zero is no limit", func(b *ai.PendingTranscription) *ai.PendingTranscription { return b.Timeout(0) }, false},
		{"90 s", func(b *ai.PendingTranscription) *ai.PendingTranscription { return b.Timeout(90 * time.Second) }, true},
		{"5 min", func(b *ai.PendingTranscription) *ai.PendingTranscription { return b.Timeout(5 * time.Minute) }, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			opt, calls, _ := fakeLoader(transcript("x"))
			c := app(t, nil, laravelwhisper.New(opt))
			if _, err := run(t, c, tc.set(ai.Transcribe(wav()).Provider(ai.Provider("whisper")))); err != nil {
				t.Fatal(err)
			}
			got := (*calls)[0]
			if got.hasDL != tc.want {
				t.Errorf("deadline on ctx = %v, want %v", got.hasDL, tc.want)
			}
		})
	}
}

// A deadline of the request is the provider's own: it ends the call with a timeout that fails over.
// A deadline or cancellation of the caller's context is the caller's: it is not wrapped and stops the chain.
func TestOwnTimeoutFailsOverCallerDeadlineDoesNot(t *testing.T) {
	slow := func(ctx context.Context, _ whisper.Audio, _ whisper.Options) (*whisper.Transcript, error) {
		<-ctx.Done()
		return nil, whisper.ContextError(ctx.Err())
	}
	var order []string
	hosted := ai.CustomService("hosted", other{"hosted", nil, &order})

	opt, _, _ := fakeLoader(slow)
	c := app(t, nil, laravelwhisper.New(opt))
	res, err := run(t, c, ai.Transcribe(wav()).Timeout(30*time.Millisecond).Failover(ai.Provider("whisper"), hosted))
	if err != nil || res.Text != "hosted" {
		t.Fatalf("own timeout should fail over: res=%+v err=%v", res, err)
	}

	opt, _, _ = fakeLoader(slow, slow)
	c = app(t, nil, laravelwhisper.New(opt))
	order = nil
	ctx, cancel := context.WithTimeout(c.Context(), 30*time.Millisecond)
	defer cancel()
	_, err = ai.Transcribe(wav()).Failover(ai.Provider("whisper"), hosted).Run(ctx)
	var pe *ai.ProviderError
	if err == nil || errors.As(err, &pe) || len(order) != 0 || !errors.Is(err, whisper.Timeout) {
		t.Fatalf("caller deadline: err=%v order=%v", err, order)
	}

	ctx, cancel = context.WithCancel(c.Context())
	cancel()
	_, err = ai.Transcribe(wav()).Failover(ai.Provider("whisper"), hosted).Run(ctx)
	if err == nil || errors.As(err, &pe) || len(order) != 0 || !errors.Is(err, context.Canceled) {
		t.Fatalf("caller cancel: err=%v order=%v", err, order)
	}
}

// Audio is the decoded Data, never the Path; a URL is refused with the framework's own error.
func TestAudioIsDecodedFromDataAndURLIsRefused(t *testing.T) {
	opt, calls, _ := fakeLoader(transcript("x"))
	c := app(t, nil, laravelwhisper.New(opt))
	p := filepath.Join(t.TempDir(), "clip.wav")
	if err := os.WriteFile(p, []byte("from-the-file"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := run(t, c, ai.Transcribe(ai.FromPath(p)).Provider(ai.Provider("whisper"))); err != nil {
		t.Fatal(err)
	}
	if a := (*calls)[0].audio; a.Kind() != whisper.AudioBytes || a.Len() != len("from-the-file") {
		t.Errorf("audio = kind %v len %d", a.Kind(), a.Len())
	}

	var order []string
	_, err := run(t, c, ai.Transcribe(ai.FromURL("https://example.invalid/a.mp3", "audio/mpeg")).
		Failover(ai.Provider("whisper"), ai.CustomService("h", other{"h", nil, &order})))
	var ua *ai.UnsupportedAttachmentError
	if !errors.As(err, &ua) || len(order) != 0 || len(*calls) != 1 {
		t.Fatalf("err = %v order=%v", err, order)
	}
}

// Language and provider options reach the language package; unknown options are refused.
func TestLanguageAndProviderOptions(t *testing.T) {
	opt, calls, _ := fakeLoader(transcript("x"), transcript("y"), transcript("z"))
	c := app(t, nil, laravelwhisper.New(opt))
	b := func() *ai.PendingTranscription { return ai.Transcribe(wav()).Provider(ai.Provider("whisper")) }
	if _, err := run(t, c, b().Language("auto").ProviderOption("whisper", "prompt", "names").ProviderOption("whisper", "threads", 3)); err != nil {
		t.Fatal(err)
	}
	if o := (*calls)[0].opts; o.Language != "" || o.Prompt != "names" || o.Threads != 3 {
		t.Errorf("options = %+v", o)
	}
	for _, bad := range []struct {
		k string
		v any
	}{{"beam", 5}, {"threads", "four"}, {"prompt", 3}} {
		_, err := run(t, c, b().ProviderOption("whisper", bad.k, bad.v))
		if !errors.Is(err, whisper.InvalidOptions) {
			t.Errorf("%s=%v: err = %v", bad.k, bad.v, err)
		}
	}
}

// The text-provider stub: the name is a text provider that fails every prompt.
func TestTextStubFailsEveryPrompt(t *testing.T) {
	c := app(t, map[string]string{"AI_PROVIDER": "whisper"}, laravelwhisper.New())
	_, err := ai.Prompt("hello").Run(c.Context())
	if !errors.Is(err, laravelwhisper.ErrNoText) {
		t.Fatalf("err = %v", err)
	}
}

// ai.CustomService works without registration.
func TestCustomServicePerCall(t *testing.T) {
	opt, _, _ := fakeLoader(transcript("x"))
	p := laravelwhisper.New(opt)
	t.Cleanup(func() { _ = p.Close() })
	c := laraveltest.New(t, laravel.Options{})
	res, err := ai.Transcribe(wav()).Provider(ai.CustomService("whisper", p)).Run(c.Context())
	if err != nil || res.Provider != "whisper" {
		t.Fatalf("res=%+v err=%v", res, err)
	}
}

// An app that tests with aitest: the fake answers by the provider's name before the provider runs.
func TestAitestInterceptsWhisperByName(t *testing.T) {
	opt, calls, _ := fakeLoader()
	c := app(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"}, laravelwhisper.New(opt))
	fake := aitest.FakeTranscriptions(c).Respond("scripted")
	res, err := ai.Transcribe(wav()).Run(c.Context())
	if err != nil || res.Text != "scripted" || res.Provider != "whisper" {
		t.Fatalf("res=%+v err=%v", res, err)
	}
	fake.AssertGeneratedTimes(1)
	fake.AssertGenerated(func(r aitest.RecordedTranscription) bool { return r.Provider == "whisper" })
	if len(*calls) != 0 {
		t.Error("the provider ran under the fake")
	}
}

// A call waiting for a model that is loading honours its own context, and a closed provider refuses calls.
func TestWaitingForALoadHonoursTheContextAndClosedRefuses(t *testing.T) {
	release := make(chan struct{})
	p := laravelwhisper.New(laravelwhisper.WithLoader(func(string) (whisper.Transcriber, error) {
		<-release
		return whispertest.New(transcript("x")), nil
	}))
	c := app(t, nil, p)
	first := make(chan error, 1)
	go func() {
		_, err := ai.Transcribe(wav()).Provider(ai.Provider("whisper")).Run(c.Context())
		first <- err
	}()
	time.Sleep(50 * time.Millisecond)
	ctx, cancel := context.WithTimeout(c.Context(), 30*time.Millisecond)
	defer cancel()
	start := time.Now()
	_, err := ai.Transcribe(wav()).Provider(ai.Provider("whisper")).Run(ctx)
	if !errors.Is(err, whisper.Timeout) || time.Since(start) > 2*time.Second {
		t.Fatalf("waiting call: err=%v after %v", err, time.Since(start))
	}
	close(release)
	if err := <-first; err != nil {
		t.Fatalf("first call: %v", err)
	}
	_ = p.Close()
	if _, err := ai.Transcribe(wav()).Provider(ai.Provider("whisper")).Run(c.Context()); !errors.Is(err, whisper.InvalidOptions) {
		t.Fatalf("after Close: %v", err)
	}
}
