package spike

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/ai"
	"go.laravel.com/config"
)

// newApp builds a real laravel.App (ai.Transcribe(...).Run needs the scope
// that only an App provides) with an explicit environment, so the test never
// reads the process environment or a .env file.
func newApp(t *testing.T, env map[string]string, opts laravel.Options) context.Context {
	t.Helper()
	opts.Env = config.NewEnv(env)
	app, err := laravel.New(opts)
	if err != nil {
		t.Fatalf("laravel.New: %v", err)
	}
	t.Cleanup(func() { _ = app.Close() })
	return app.Context(context.Background())
}

func audioFile(t *testing.T) string {
	p := filepath.Join(t.TempDir(), "clip.wav")
	if err := os.WriteFile(p, []byte("RIFFfake"), 0o600); err != nil {
		t.Fatal(err)
	}
	return p
}

// 1. A package registers a named transcription provider through the Registrar,
// and AI_TRANSCRIPTION_PROVIDER selects it; with no per-call target at all.
func TestPackageRegistersNamedProviderSelectedByEnv(t *testing.T) {
	rec := &Recorder{}
	pkg := Package{Provider: &FakeWithText{Fake{Rec: rec, ProviderName: "whisper"}}}
	ctx := newApp(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"}, laravel.Options{Packages: []laravel.Package{pkg}})

	res, err := ai.Transcribe(ai.FromPath(audioFile(t))).Language("it").Run(ctx)
	if err != nil {
		t.Fatalf("Run: %v", err)
	}
	if res.Text != "canned transcript" || res.Provider != "whisper" || res.Model != "fake-base" {
		t.Fatalf("response = %+v", res)
	}
	calls := rec.Calls()
	if len(calls) != 1 {
		t.Fatalf("calls = %d", len(calls))
	}
	c := calls[0]
	// How ctx and Timeout reach the provider.
	if c.Req.Timeout != 120*time.Second {
		t.Errorf("default Timeout = %v, want 120s", c.Req.Timeout)
	}
	if c.HasDeadline {
		t.Errorf("ctx carries a deadline %v: the framework does not apply Timeout to ctx", c.Deadline)
	}
	// Language is a hint on the request; the response type has no language field.
	if c.Req.Language != "it" {
		t.Errorf("Language = %q", c.Req.Language)
	}
	// Audio arrives resolved: a path is read whole and base64-encoded into Data.
	if c.Req.Audio.Kind != ai.AttachmentBase64 || c.Req.Audio.Data == "" || c.Req.Audio.MediaType != "audio/wav" {
		t.Errorf("Audio = kind %q type %q data-len %d", c.Req.Audio.Kind, c.Req.Audio.MediaType, len(c.Req.Audio.Data))
	}
	if c.Req.Audio.Path == "" {
		t.Errorf("Path was dropped; the original local path is still on the attachment")
	}
	if c.Req.Model != "fake-base" {
		t.Errorf("Model = %q (DefaultTranscriptionModel)", c.Req.Model)
	}
}

// Env values are lowercased, the name is looked up lazily, and an unknown name
// is an error at Run, not at New.
func TestEnvNameIsLowercasedAndUnknownNameFailsAtRun(t *testing.T) {
	rec := &Recorder{}
	pkg := Package{Provider: &FakeWithText{Fake{Rec: rec, ProviderName: "whisper"}}}
	ctx := newApp(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "Whisper"}, laravel.Options{Packages: []laravel.Package{pkg}})
	if _, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Run(ctx); err != nil {
		t.Fatalf("mixed-case env: %v", err)
	}

	ctx = newApp(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "nope"}, laravel.Options{})
	_, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Run(ctx)
	if err == nil || !strings.Contains(err.Error(), `unknown provider "nope"`) {
		t.Fatalf("err = %v", err)
	}
}

// 2. The registration route costs a TextProvider stub: a transcription-only
// type is not an ai.TextProvider, so Registrar.AIProvider and
// Options.AIProviders (typed ai.TextProvider) refuse it at compile time.
// The stub also makes the name a text provider that fails on every prompt.
func TestTranscriptionOnlyTypeIsNotATextProvider(t *testing.T) {
	var f any = &Fake{ProviderName: "whisper"}
	if _, ok := f.(ai.TextProvider); ok {
		t.Fatal("a transcription-only Fake must not satisfy ai.TextProvider")
	}
	if _, ok := f.(ai.TranscriptionProvider); !ok {
		t.Fatal("Fake must satisfy ai.TranscriptionProvider")
	}

	pkg := Package{Provider: &FakeWithText{Fake{ProviderName: "whisper"}}}
	ctx := newApp(t, map[string]string{"AI_PROVIDER": "whisper"}, laravel.Options{Packages: []laravel.Package{pkg}})
	_, err := ai.Prompt("hello").Run(ctx)
	if !errors.Is(err, ErrNoText) {
		t.Fatalf("AI_PROVIDER=whisper prompt err = %v, want the stub's ErrNoText", err)
	}
}

// 3. Registry.RegisterService registers a transcription-only provider, but a
// package has no hook that reaches the Registry: only app code that holds the
// *App can call it.
func TestRegisterServiceNeedsTheAppNotAPackage(t *testing.T) {
	rec := &Recorder{}
	app, err := laravel.New(laravel.Options{Env: config.NewEnv(map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"})})
	if err != nil {
		t.Fatal(err)
	}
	defer app.Close()
	ctx := app.Context(context.Background())

	if _, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Run(ctx); err == nil {
		t.Fatal("expected unknown provider before registration")
	}
	ai.From(ctx).RegisterService("whisper", &Fake{Rec: rec, ProviderName: "whisper"}) // no TextProvider stub
	if _, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Run(ctx); err != nil {
		t.Fatalf("after RegisterService: %v", err)
	}
	// ai.From(ctx) needs an App-scoped ctx. A package's Register gets only a
	// *laravel.Registrar, whose AI methods are AIProvider and AIDriver
	// (package.go:361, :380); there is no method that forwards to
	// RegisterService (checked with grep over the tag: see findings).
}

// 4. The per-call floor: ai.CustomService, no registration at all.
func TestCustomServicePerCall(t *testing.T) {
	rec := &Recorder{}
	ctx := newApp(t, nil, laravel.Options{})
	res, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).
		Provider(ai.CustomService("whisper", &Fake{Rec: rec, ProviderName: "whisper"})).Run(ctx)
	if err != nil || res.Provider != "whisper" {
		t.Fatalf("res=%+v err=%v", res, err)
	}
}

// 5. The response's Provider and the provider-options key come from Name(),
// not from the registered key.
func TestNameNotRegistryKeyIsWhatTheFrameworkUses(t *testing.T) {
	rec := &Recorder{}
	pkg := Package{Provider: &FakeWithText{Fake{Rec: rec, ProviderName: "whisper-local"}}}
	ctx := newApp(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"}, laravel.Options{Packages: []laravel.Package{pkg}})

	res, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).
		ProviderOption("whisper", "beam", 5).ProviderOption("whisper-local", "threads", 4).
		Header("X-A", "1").Run(ctx)
	if err != nil {
		t.Fatal(err)
	}
	if res.Provider != "whisper-local" {
		t.Errorf("Provider = %q, want Name()", res.Provider)
	}
	opts := rec.Calls()[0].Req.ProviderOptions
	if _, ok := opts["beam"]; ok || opts["threads"] != 4 {
		t.Errorf("ProviderOptions = %v: only the Name() key is delivered", opts)
	}
	if rec.Calls()[0].Req.Headers["X-A"] != "1" {
		t.Errorf("headers = %v", rec.Calls()[0].Req.Headers)
	}
}

// 6. Timeout and ctx.
func TestTimeoutIsAdvisoryAndCtxIsTheCallers(t *testing.T) {
	rec := &Recorder{}
	slow := &Fake{Rec: rec, ProviderName: "slow", Do: func(ctx context.Context, req ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
		time.Sleep(150 * time.Millisecond) // ignores req.Timeout on purpose
		return &ai.TranscriptionProviderResponse{Text: "late"}, nil
	}}
	ctx := newApp(t, nil, laravel.Options{})

	// A provider that ignores Timeout is never cut off by the framework.
	res, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Timeout(30 * time.Millisecond).
		Provider(ai.CustomService("slow", slow)).Run(ctx)
	if err != nil || res.Text != "late" {
		t.Fatalf("res=%+v err=%v: the framework must not enforce Timeout", res, err)
	}
	if got := rec.Calls()[0].Req.Timeout; got != 30*time.Millisecond {
		t.Errorf("Timeout = %v", got)
	}

	// Timeout(0) arrives as 0 (built-ins read <= 0 as "no timeout"), and an
	// explicit 120 s is indistinguishable from the default.
	_, _ = ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Timeout(0).Provider(ai.CustomService("slow", slow)).Run(ctx)
	_, _ = ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Timeout(120 * time.Second).Provider(ai.CustomService("slow", slow)).Run(ctx)
	_, _ = ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Provider(ai.CustomService("slow", slow)).Run(ctx)
	c := rec.Calls()
	if c[1].Req.Timeout != 0 || c[2].Req.Timeout != c[3].Req.Timeout || c[3].Req.Timeout != 120*time.Second {
		t.Errorf("timeouts = %v %v %v", c[1].Req.Timeout, c[2].Req.Timeout, c[3].Req.Timeout)
	}

	// The caller's ctx reaches the provider: a deadline set by the caller is
	// visible, and a cancelled ctx is passed through (Run does not check it).
	dctx, cancel := context.WithTimeout(ctx, time.Hour)
	defer cancel()
	_, _ = ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Provider(ai.CustomService("slow", slow)).Run(dctx)
	if !rec.Calls()[4].HasDeadline {
		t.Error("caller deadline not visible to the provider")
	}
	cctx, cancel2 := context.WithCancel(ctx)
	cancel2()
	_, _ = ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Provider(ai.CustomService("slow", slow)).Run(cctx)
	if rec.Calls()[5].CtxErr == nil {
		t.Error("cancelled ctx should reach the provider cancelled")
	}
}

// own error types
type quotaErr struct{}

func (quotaErr) Error() string { return "quota" }

// asErr makes errors.As(err, &*ai.RateLimitedError) succeed, the one hook
// that needs no wrapper type.
type asErr struct{}

func (asErr) Error() string { return "model busy" }
func (asErr) As(target any) bool {
	if p, ok := target.(**ai.RateLimitedError); ok {
		*p = &ai.RateLimitedError{Provider: "whisper", Message: "model busy"}
		return true
	}
	return false
}

// 7. Which errors fail over. The first of two candidates fails with err; does
// the second run?
func TestFailoverEligibility(t *testing.T) {
	cases := []struct {
		name string
		err  error
		want bool
	}{
		{"RateLimitedError", &ai.RateLimitedError{Provider: "a"}, true},
		{"RateLimitedError permanent", &ai.RateLimitedError{Provider: "a", Permanent: true}, false},
		{"OverloadedError", &ai.OverloadedError{Provider: "a"}, true},
		{"InsufficientCreditsError", &ai.InsufficientCreditsError{Provider: "a"}, true},
		{"ProviderError Retryable", &ai.ProviderError{Provider: "a", Retryable: true}, true},
		{"ProviderError 500", &ai.ProviderError{Provider: "a", Status: 500}, true},
		{"ProviderError 503", &ai.ProviderError{Provider: "a", Status: 503}, true},
		{"ProviderError 408", &ai.ProviderError{Provider: "a", Status: 408}, true},
		{"ProviderError 429", &ai.ProviderError{Provider: "a", Status: 429}, true},
		{"ProviderError 400", &ai.ProviderError{Provider: "a", Status: 400}, false},
		{"ProviderError 404", &ai.ProviderError{Provider: "a", Status: 404}, false},
		{"ProviderError plain", &ai.ProviderError{Provider: "a"}, false},
		{"wrapped %w RateLimitedError", fmt.Errorf("x: %w", &ai.RateLimitedError{Provider: "a"}), true},
		{"plain errors.New", errors.New("boom"), false},
		{"context.DeadlineExceeded", context.DeadlineExceeded, false},
		{"context.Canceled", context.Canceled, false},
		{"ErrCancelled (what built-ins return on their own timeout)", fmt.Errorf("%w: %v", ai.ErrCancelled, context.DeadlineExceeded), false},
		{"UnsupportedAttachmentError", &ai.UnsupportedAttachmentError{Provider: "a"}, false},
		{"own error type", quotaErr{}, false},
		{"own type wrapped in ProviderError{Retryable}", &ai.ProviderError{Provider: "a", Retryable: true, Err: quotaErr{}}, true},
		{"own type with an As method for RateLimitedError", asErr{}, true},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			ctx := newApp(t, nil, laravel.Options{})
			var order []string
			mk := func(name string, err error) ai.ProviderTarget {
				return ai.CustomService(name, &Fake{ProviderName: name, Do: func(context.Context, ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
					order = append(order, name)
					if err != nil {
						return nil, err
					}
					return &ai.TranscriptionProviderResponse{Text: name}, nil
				}})
			}
			res, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Failover(mk("a", tc.err), mk("b", nil)).Run(ctx)
			if tc.want {
				if err != nil || res.Provider != "b" || len(order) != 2 {
					t.Errorf("want failover to b: res=%+v err=%v order=%v", res, err, order)
				}
			} else {
				if err == nil || len(order) != 1 || !errors.Is(err, tc.err) && err != tc.err {
					t.Errorf("want the chain to stop at a: res=%+v err=%v order=%v", res, err, order)
				}
			}
		})
	}

	// The last candidate's eligible error is just returned.
	ctx := newApp(t, nil, laravel.Options{})
	only := ai.CustomService("a", &Fake{ProviderName: "a", Do: func(context.Context, ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
		return nil, &ai.OverloadedError{Provider: "a"}
	}})
	_, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Failover(only).Run(ctx)
	var o *ai.OverloadedError
	if !errors.As(err, &o) {
		t.Fatalf("single candidate: err = %v", err)
	}
}

// 8. A remote URL attachment reaches the provider unresolved.
func TestURLAudioIsNotResolved(t *testing.T) {
	rec := &Recorder{}
	ctx := newApp(t, nil, laravel.Options{})
	_, err := ai.Transcribe(ai.FromURL("https://example.invalid/a.mp3", "audio/mpeg")).
		Provider(ai.CustomService("w", &Fake{Rec: rec, ProviderName: "w"})).Run(ctx)
	if err != nil {
		t.Fatal(err)
	}
	a := rec.Calls()[0].Req.Audio
	if a.Kind != ai.AttachmentURL || a.Data != "" || a.URL == "" {
		t.Errorf("audio = %+v", a)
	}
}

// 9. Nothing in the response carries a language: the response structs have
// exactly the fields below (a change here means the gap is closed).
func TestResponseHasNoLanguageField(t *testing.T) {
	for _, v := range []any{ai.TranscriptionResponse{}, ai.TranscriptionProviderResponse{}, ai.TranscriptionSegment{}, ai.TranscriptionUsage{}} {
		s := fmt.Sprintf("%+v", v)
		if strings.Contains(strings.ToLower(s), "lang") {
			t.Errorf("%T now has a language field: %s", v, s)
		}
	}
}

type appServices struct{}

// 10. The app-level route: Options.Services receives the *App, so the
// application (not a package) can call Registry.RegisterService with a
// transcription-only provider and no TextProvider stub.
func TestOptionsServicesCanRegisterService(t *testing.T) {
	rec := &Recorder{}
	ctx := newApp(t, map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"}, laravel.Options{
		Services: func(_ *config.Env, app *laravel.App) any {
			ai.From(app.Context(context.Background())).RegisterService("whisper", &Fake{Rec: rec, ProviderName: "whisper"})
			return &appServices{}
		},
	})
	if res, err := ai.Transcribe(ai.FromBytes([]byte("x"), "audio/wav")).Run(ctx); err != nil || res.Provider != "whisper" {
		t.Fatalf("res=%+v err=%v", res, err)
	}
}
