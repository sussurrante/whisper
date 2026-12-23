package whisper

import (
	"context"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"strings"
	"sync"
	"sync/atomic"
	"time"
	"unsafe"
)

// Options are the per-call settings, passed by value. The zero value is the defaults: the language
// is detected, there is no prompt, and the thread count is the one WithThreads set or the core's
// own min(4, available cores). Nothing is checked here: a value outside its range is invalid_options
// from the core. The Timeout and the abort are the call's context.
type Options struct {
	// Language forces a language by its engine code ("en", "it"). "" detects it.
	Language string
	// Prompt is an initial prompt for the decoder.
	Prompt string
	// Threads is the thread count, 1 to 512; 0 is the default. A negative count is invalid_options.
	Threads int
}

// Transcriber is the seam between a caller and a Loaded model: *Model implements it, and a fake can
// stand in for it. Close is not on it.
type Transcriber interface {
	Transcribe(ctx context.Context, audio Audio, opts Options) (*Transcript, error)
}

// abortJob is one call's abort flag, read by the once-registered callback through user_data.
type abortJob struct {
	id      uintptr
	aborted atomic.Bool
}

// Model is a Loaded model: fixed at load, held in memory for reuse across transcriptions, running one
// transcription at a time. It is safe for concurrent use: calls are serialised by a context-aware
// semaphore, so the time a call waits counts against its Timeout (and is reported in Diagnostics as
// x_wait_ms). Close frees it.
type Model struct {
	w    *Whisper
	lib  *ffiLib
	path string

	sem chan struct{} // one token: whoever holds it owns handle and pendingLoad

	mu     sync.Mutex // guards closed
	closed bool

	handle      unsafe.Pointer // nil after a failure that leaves the engine in doubt: the next call loads again
	pendingLoad *time.Duration // the load the next call reports as load_ms
}

var _ Transcriber = (*Model)(nil)

// Load loads a model: a Model ID of the registry (resolved in the Model cache: Load never downloads)
// or a file path (a Custom model: outside the registry and never downloaded or verified by this
// package). A reference with a path separator is a path. It resolves the model first, then the host's
// target and the Native core (verified, then loaded).
//
// A model that is not cached is model_missing, naming Models().Download; a cached file that is not the
// registry's size is model_corrupt (its content is not re-hashed here: Models().Verify does that); an
// ID the registry lists as a VAD model is invalid_options.
func (w *Whisper) Load(ref string) (*Model, error) {
	path, err := w.resolveModel(ref)
	if err != nil {
		return nil, err
	}
	lib, err := w.openCore()
	if err != nil {
		return nil, err
	}
	started := time.Now()
	handle, err := lib.loadModel(path)
	if err != nil {
		return nil, err
	}
	load := time.Since(started)
	m := &Model{w: w, lib: lib, path: path, sem: make(chan struct{}, 1), handle: handle, pendingLoad: &load}
	m.sem <- struct{}{}
	return m, nil
}

// LoadDefault loads DefaultModel.
func (w *Whisper) LoadDefault() (*Model, error) { return w.Load(w.DefaultModel()) }

func (w *Whisper) resolveModel(ref string) (string, error) {
	if strings.ContainsRune(ref, 0) {
		return "", NewError(InvalidOptions, "the model reference holds a NUL byte")
	}
	if strings.ContainsRune(ref, os.PathSeparator) {
		st, err := os.Stat(ref)
		if err != nil || st.IsDir() {
			return "", NewError(ModelMissing, "the model file "+ref+" does not exist")
		}
		return ref, nil
	}
	entry, err := requireModel(ref)
	if err != nil {
		return "", err
	}
	if entry.Kind != "transcription" {
		return "", NewError(InvalidOptions, fmt.Sprintf("'%s' is a %s model, not a transcription model", ref, entry.Kind))
	}
	models := w.Models()
	path, err := models.pinnedPath(entry)
	if err != nil {
		return "", err
	}
	if !isRegular(path) {
		return "", NewError(ModelMissing, fmt.Sprintf("model '%s' is not in the cache (%s): run Models().Download(ctx, \"%s\", nil)", ref, path, ref))
	}
	if st, err := os.Stat(path); err != nil || st.Size() != entry.Size {
		var size int64
		if err == nil {
			size = st.Size()
		}
		return "", NewError(ModelCorrupt, fmt.Sprintf("%s is %d bytes, the registry says %d: remove it and run Models().Download(ctx, \"%s\", nil)", path, size, entry.Size, ref))
	}
	return path, nil
}

// openCore checks the host, verifies the core library against the pin, loads it and checks that it
// reports the pinned version. Nothing native runs before the checks pass.
func (w *Whisper) openCore() (*ffiLib, error) {
	path, loadPath, f, err := w.verifiedLibrary()
	if err != nil {
		return nil, err
	}
	lib, err := openLibrary(path, loadPath, f)
	if err != nil {
		return nil, err
	}
	pinned, err := pinnedVersion()
	if err != nil {
		return nil, err
	}
	reported, err := lib.coreVersion()
	if err != nil {
		return nil, err
	}
	if reported != pinned {
		shown := reported
		if shown == "" {
			shown = "none"
		}
		return nil, NewError(CoreVersionMismatch, fmt.Sprintf("the Native core reports version %s but this module pins %s: run `%s` to install the pinned core", shown, pinned, installCommand))
	}
	return lib, nil
}

// Close frees the model once the call that is running (if any) has finished. It is idempotent.
// Transcribe after Close fails with invalid_options.
func (m *Model) Close() error {
	m.mu.Lock()
	if m.closed {
		m.mu.Unlock()
		return nil
	}
	m.closed = true
	m.mu.Unlock()
	<-m.sem // waits for the call that holds the model
	if m.handle != nil {
		m.lib.freeModel(m.handle)
		m.handle = nil
	}
	m.sem <- struct{}{}
	return nil
}

func (m *Model) isClosed() bool {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.closed
}

// discardsTheEngine: a failure after which the engine's state is in doubt, not reused (ADR 0004's
// runtime rule). A stopped run leaves the Loaded model usable.
func discardsTheEngine(c Category) bool { return c == InferenceFailed || c == Internal }

// Transcribe transcribes one audio input. ctx carries the Timeout and the abort: an already-ended
// context returns before any native call; a deadline becomes the core's Timeout and a cancellation
// stops the run at the engine's next checkpoint (best effort: one encoder pass at worst). A Timeout
// is a *Error of category Timeout and a cancellation one of category Aborted, both unwrapping to
// ctx.Err(). After inference_failed or internal the model loads itself again on the next call.
func (m *Model) Transcribe(ctx context.Context, audio Audio, opts Options) (*Transcript, error) {
	if audio.kind != AudioFile && audio.kind != AudioBytes && audio.kind != AudioSamples {
		return nil, NewError(InvalidOptions, "the Audio is empty: make one with whisper.File, whisper.Bytes or whisper.Samples")
	}
	if opts.Threads < 0 {
		return nil, NewError(InvalidOptions, "threads must be 1 to 512")
	}
	if t := m.w.cfg.timeout; t != nil {
		if *t <= 0 {
			return nil, NewError(InvalidOptions, "the Timeout must be positive")
		}
		var cancel context.CancelFunc
		ctx, cancel = context.WithTimeout(ctx, *t)
		defer cancel()
	}
	if err := ctx.Err(); err != nil {
		return nil, ctxError(err)
	}
	waited := time.Now()
	select {
	case <-m.sem:
	case <-ctx.Done():
		return nil, ctxError(ctx.Err())
	}
	defer func() { m.sem <- struct{}{} }()
	wait := time.Since(waited)
	if m.isClosed() {
		return nil, NewError(InvalidOptions, "the model is closed")
	}

	options := optionsJSON(opts, m.w.cfg.threads)
	if m.handle == nil {
		started := time.Now()
		handle, err := m.lib.loadModel(m.path)
		if err != nil {
			return nil, err
		}
		load := time.Since(started)
		m.handle, m.pendingLoad = handle, &load
	}
	// The Timeout covers the whole call, the wait and a reload included: what is left goes to the core.
	run, err := m.w.runJSON(ctx)
	if err != nil {
		return nil, err
	}

	job := newAbortJob()
	defer job.done()
	stop := context.AfterFunc(ctx, func() { job.aborted.Store(true) })
	defer stop()

	text, err := m.lib.transcribe(m.handle, audio, options, run, job)
	if err != nil {
		return nil, err
	}
	t, perr := parseEnvelope(text)
	if perr != nil {
		var e *Error
		if asError(perr, &e) {
			if discardsTheEngine(e.Category) {
				m.lib.freeModel(m.handle)
				m.handle = nil
			}
			if e.Category == Timeout || e.Category == Aborted {
				// The core's own Timeout and the abort flag race when the deadline passes: the context's
				// error says which it was (DeadlineExceeded is a Timeout, Canceled an abort).
				if cause := ctx.Err(); cause != nil {
					return nil, ctxError(cause)
				}
				if e.Category == Timeout {
					e = &Error{Category: Timeout, Message: e.Message, err: context.DeadlineExceeded}
				}
			}
			return nil, e
		}
		return nil, perr
	}
	t.Diagnostics.Load, m.pendingLoad = m.pendingLoad, nil
	if t.Diagnostics.Extra == nil {
		t.Diagnostics.Extra = map[string]any{}
	}
	t.Diagnostics.Extra["x_wait_ms"] = wait.Milliseconds()
	m.w.warn(t.Diagnostics.Warnings)
	return t, nil
}

func (w *Whisper) warn(ws []Warning) {
	if w.cfg.logger == nil {
		return
	}
	for _, x := range ws {
		w.cfg.logger.Warn(x.Message, "code", x.Code)
	}
}

// optionsJSON is options.schema.json: only the keys that are set, so an unset key means the default.
func optionsJSON(o Options, newThreads *int) string {
	m := map[string]any{}
	if o.Language != "" {
		m["language"] = o.Language
	}
	if o.Prompt != "" {
		m["prompt"] = o.Prompt
	}
	switch {
	case o.Threads > 0:
		m["threads"] = o.Threads
	case newThreads != nil:
		m["threads"] = *newThreads
	}
	b, _ := json.Marshal(m)
	return string(b)
}

// runJSON is run.schema.json: the Timeout left before ctx's deadline in whole milliseconds, rounded up
// and never zero, and the external decoder's location.
func (w *Whisper) runJSON(ctx context.Context) (string, error) {
	m := map[string]any{}
	if deadline, ok := ctx.Deadline(); ok {
		left := time.Until(deadline)
		if left <= 0 {
			return "", newErrorf(Timeout, context.DeadlineExceeded, "the Timeout expired before the transcription started")
		}
		m["timeout_ms"] = timeoutMS(left)
	}
	switch w.cfg.ffmpeg {
	case ffmpegOff:
		m["external_decoder"] = false
	case ffmpegPath:
		m["external_decoder"] = w.cfg.ffmpegPath
	}
	b, _ := json.Marshal(m)
	return string(b), nil
}

// timeoutMS rounds a duration up to whole milliseconds: a positive Timeout is never turned into the
// invalid zero.
func timeoutMS(d time.Duration) int64 {
	if d <= 0 {
		return 0
	}
	whole := int64(d / time.Millisecond)
	if d%time.Millisecond != 0 {
		whole++
	}
	if whole > math.MaxInt32 {
		return math.MaxInt32
	}
	return whole
}

// parseEnvelope reads the core's envelope: the Transcript with its Diagnostics, or the error.
func parseEnvelope(text string) (*Transcript, error) {
	internal := func(why string) error { return NewError(Internal, "unreadable envelope from the core: "+why) }
	var e struct {
		OK     bool             `json:"ok"`
		Result *json.RawMessage `json:"result"`
		Diag   *json.RawMessage `json:"diag"`
		Error  *struct {
			Code    string `json:"code"`
			Message string `json:"message"`
		} `json:"error"`
	}
	if err := json.Unmarshal([]byte(text), &e); err != nil {
		return nil, internal(err.Error())
	}
	switch {
	case e.OK && e.Result != nil && e.Diag != nil && e.Error == nil:
		var t Transcript
		if err := json.Unmarshal(*e.Result, &t); err != nil {
			return nil, internal(err.Error())
		}
		if err := json.Unmarshal(*e.Diag, &t.Diagnostics); err != nil {
			return nil, internal(err.Error())
		}
		return &t, nil
	case !e.OK && e.Error != nil:
		return nil, NewError(CategoryFromCode(e.Error.Code), e.Error.Message)
	}
	return nil, internal("not a success and not a failure")
}
