// Package laravelwhisper registers local Whisper as a transcription provider in the AI SDK of
// go.laravel.com: the Native core runs in your process, with no service and no HTTP call.
package laravelwhisper

import (
	"context"
	"encoding/base64"
	"fmt"
	"io"
	"sync"
	"time"

	whisper "github.com/sussurrante/whisper-go"
	laravel "go.laravel.com"
	"go.laravel.com/ai"
)

// Name is the registered name and the provider's own: AI_TRANSCRIPTION_PROVIDER=whisper, ai.Provider
// ("whisper"), and the key of its provider options.
const Name = "whisper"

// Version is this module's own version, 0.x until go.laravel.com is 1.0 or documents its extension point.
const Version = "0.0.0"

// frameworkDefaultTimeout is the request timeout go.laravel.com passes when the call set none. The
// request cannot tell it from an explicit .Timeout(120*time.Second), so it counts as unset.
const frameworkDefaultTimeout = 120 * time.Second

// Option configures New.
type Option func(*Provider)

// WithWhisper sets the language package's entry point (cache root, Native core location, external
// decoder, thread count, default timeout and default model). Unset: whisper.New() with its defaults,
// which read the SUSSURRANTE_WHISPER_* environment variables.
func WithWhisper(w *whisper.Whisper) Option { return func(p *Provider) { p.whisper = w } }

// Provider is Whisper as a go.laravel.com transcription provider. It is also a laravel.Package, so
// Options.Packages takes it as it is, and an ai.TextProvider whose methods only fail (see ErrNoText).
// It is safe for concurrent calls; models stay loaded between calls, one transcription at a time per model (a waiting call honours its own ctx).
type Provider struct {
	whisper *whisper.Whisper
	load    func(model string) (whisper.Transcriber, error)

	mu     sync.Mutex
	closed bool
	models map[string]*slot
}

// slot is one model: a one-token semaphore, so that a caller waiting for a load honours its own ctx.
type slot struct {
	sem chan struct{}
	t   whisper.Transcriber
}

var (
	_ ai.TranscriptionProvider = (*Provider)(nil)
	_ ai.TextProvider          = (*Provider)(nil)
	_ laravel.Package          = (*Provider)(nil)
)

// New builds the provider. It does no I/O: the Native core and a model load at the first call that
// names the model.
func New(opts ...Option) *Provider {
	p := &Provider{models: map[string]*slot{}}
	for _, o := range opts {
		o(p)
	}
	if p.whisper == nil {
		p.whisper, _ = whisper.New() // no options, no error
	}
	if p.load == nil {
		p.load = func(model string) (whisper.Transcriber, error) { return p.whisper.Load(model) }
	}
	return p
}

// Register registers the provider under Name. Laravel may call it more than once; each call registers
// the same value.
func (p *Provider) Register(app *laravel.Registrar) error {
	app.AIProvider(Name, p)
	return nil
}

// Close frees the loaded models; call it when no transcription is running. A call after it fails with
// invalid_options.
func (p *Provider) Close() error {
	p.mu.Lock()
	defer p.mu.Unlock()
	p.closed = true
	var first error
	for k, s := range p.models {
		if c, ok := s.t.(io.Closer); ok {
			if err := c.Close(); err != nil && first == nil {
				first = err
			}
		}
		delete(p.models, k)
	}
	return first
}

func (p *Provider) Name() string { return Name }

// DefaultTranscriptionModel is the language package's default model ID (WithWhisper's WithDefaultModel, else base).
func (p *Provider) DefaultTranscriptionModel() string {
	return p.whisper.DefaultModel()
}

func (p *Provider) transcriber(ctx context.Context, model string) (whisper.Transcriber, error) {
	p.mu.Lock()
	if p.closed {
		p.mu.Unlock()
		return nil, whisper.NewError(whisper.InvalidOptions, "the whisper provider is closed")
	}
	s := p.models[model]
	if s == nil {
		s = &slot{sem: make(chan struct{}, 1)}
		p.models[model] = s
	}
	p.mu.Unlock()
	select {
	case s.sem <- struct{}{}:
	case <-ctx.Done():
		return nil, whisper.ContextError(ctx.Err())
	}
	defer func() { <-s.sem }()
	if s.t == nil {
		t, err := p.load(model)
		if err != nil {
			return nil, err
		}
		s.t = t
	}
	return s.t, nil
}

// Transcribe is ai.TranscriptionProvider. See the README for the rules it applies.
func (p *Provider) Transcribe(ctx context.Context, req ai.TranscriptionRequest) (*ai.TranscriptionProviderResponse, error) {
	if req.Diarize {
		// ADR 0009: the one usage error that fails over, so that a provider that diarizes can follow.
		e := whisper.NewError(whisper.InvalidOptions, "Whisper does not diarize: remove Diarize, or list a provider that does after it for failover")
		return nil, failover(e)
	}
	opts, err := options(req)
	if err != nil {
		return nil, err
	}
	audio, err := audioOf(req.Audio)
	if err != nil {
		return nil, err
	}

	callCtx := ctx
	if d := effectiveTimeout(req.Timeout); d > 0 {
		var cancel context.CancelFunc
		callCtx, cancel = context.WithTimeout(ctx, d)
		defer cancel()
	}
	t, err := p.transcriber(callCtx, req.Model)
	if err != nil {
		return nil, mapError(ctx, err)
	}
	tr, err := t.Transcribe(callCtx, audio, opts)
	if err != nil {
		return nil, mapError(ctx, err)
	}
	return response(tr, req.Model), nil
}

// effectiveTimeout: 0 and below is no limit, the framework's 120 s default counts as unset (no limit
// from here; the language package's own default timeout, if configured, still applies).
func effectiveTimeout(d time.Duration) time.Duration {
	if d == frameworkDefaultTimeout || d < 0 {
		return 0
	}
	return d
}

func options(req ai.TranscriptionRequest) (whisper.Options, error) {
	var o whisper.Options
	if req.Language != "auto" {
		o.Language = req.Language
	}
	for k, v := range req.ProviderOptions {
		switch k {
		case "prompt":
			s, ok := v.(string)
			if !ok {
				return o, whisper.NewError(whisper.InvalidOptions, "the provider option prompt must be a string")
			}
			o.Prompt = s
		case "threads":
			n, ok := integer(v)
			if !ok {
				return o, whisper.NewError(whisper.InvalidOptions, "the provider option threads must be an integer")
			}
			o.Threads = n
		default:
			return o, whisper.NewError(whisper.InvalidOptions, fmt.Sprintf("the whisper provider does not know the provider option %q (it accepts prompt and threads)", k))
		}
	}
	return o, nil
}

func integer(v any) (int, bool) {
	switch n := v.(type) {
	case int:
		return n, true
	case int64:
		return int(n), true
	case float64:
		if n == float64(int(n)) {
			return int(n), true
		}
	}
	return 0, false
}

// audioOf always decodes Data: for a path, a stored file and an upload alike the framework has read
// the file into Data and Path may not be local. A URL is not resolved by the framework.
func audioOf(a ai.Attachment) (whisper.Audio, error) {
	if a.Kind == ai.AttachmentURL {
		return whisper.Audio{}, &ai.UnsupportedAttachmentError{Provider: Name, Message: "a remote URL is not fetched by the whisper provider: download the file first, or use ai.FromPath, ai.FromBytes or a stored file"}
	}
	if a.Data == "" {
		return whisper.Audio{}, whisper.NewError(whisper.AudioUnreadable, "the audio attachment carries no data")
	}
	b, err := base64.StdEncoding.DecodeString(a.Data)
	if err != nil {
		return whisper.Audio{}, whisper.NewErrorFrom(whisper.AudioUnreadable, "the audio attachment is not valid base64", err)
	}
	return whisper.Bytes(b), nil
}

func response(t *whisper.Transcript, model string) *ai.TranscriptionProviderResponse {
	segs := make([]ai.TranscriptionSegment, len(t.Segments))
	for i, s := range t.Segments {
		segs[i] = ai.TranscriptionSegment{Text: s.Text, StartSeconds: s.Start.Seconds(), EndSeconds: s.End.Seconds()}
	}
	secs := t.Duration.Seconds()
	return &ai.TranscriptionProviderResponse{Text: t.Text, Segments: segs, Model: model, Usage: ai.TranscriptionUsage{AudioSeconds: &secs}}
}

// DefaultModel, GenerateText and StreamText make Provider an ai.TextProvider, which is the only type
// Registrar.AIProvider takes. They fail.
func (p *Provider) DefaultModel(ai.Model) string { return "unsupported" }

func (p *Provider) GenerateText(context.Context, ai.TextRequest) (ai.TextStep, error) {
	return ai.TextStep{}, ErrNoText
}

func (p *Provider) StreamText(context.Context, ai.TextRequest) textSeq {
	return func(yield func(ai.StreamChunk, error) bool) { yield(ai.StreamChunk{}, ErrNoText) }
}
