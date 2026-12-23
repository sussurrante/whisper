//go:build linux || darwin

package whisper

import (
	"encoding/json"
	"fmt"
	"os"
	"runtime"
	"sync"
	"sync/atomic"
	"unsafe"

	"github.com/ebitengine/purego"
)

// The FFI adapter (ADR 0002): the Native core's JSON C ABI through purego, with no cgo. One loaded
// library per file per process; the callbacks are registered once per process (purego allows about
// 2000 and never frees them) and per-job state goes through user_data.
//
//	char      *wsp_info(void);
//	wsp_model *wsp_model_load(const char *path, char **error_envelope);
//	char      *wsp_transcribe_file_run(wsp_model *, const char *path, const char *options_json,
//	                                   const char *run_json, int (*abort)(void *), void *user_data);
//	char      *wsp_transcribe_buffer(wsp_model *, const uint8_t *data, size_t len, const char *options_json,
//	                                 const char *run_json, int (*abort)(void *), void *user_data);
//	char      *wsp_transcribe_samples(wsp_model *, const float *samples, size_t len, const char *options_json,
//	                                  const char *run_json, int (*abort)(void *), void *user_data);
//	void       wsp_model_free(wsp_model *);
//	void       wsp_string_free(char *);
type ffiLib struct {
	path string
	file *os.File // the descriptor the library was hashed through, kept open for the process's life

	info       func() unsafe.Pointer
	modelLoad  func(path *byte, errorEnvelope *unsafe.Pointer) unsafe.Pointer
	fileRun    func(model unsafe.Pointer, path, options, run *byte, abort, userData uintptr) unsafe.Pointer
	buffer     func(model unsafe.Pointer, data *byte, n uintptr, options, run *byte, abort, userData uintptr) unsafe.Pointer
	samples    func(model unsafe.Pointer, samples *float32, n uintptr, options, run *byte, abort, userData uintptr) unsafe.Pointer
	modelFree  func(model unsafe.Pointer)
	stringFree func(s unsafe.Pointer)
}

var (
	libsMu sync.Mutex
	libs   = map[string]*ffiLib{}
)

// openLibrary dlopens the verified library. loadPath names the descriptor it was hashed through. A
// second call for the same path returns the first handle: a library is loaded once per process (a
// second copy at another path aborts on libomp's duplicate-runtime check).
func openLibrary(path, loadPath string, f *os.File) (*ffiLib, error) {
	libsMu.Lock()
	defer libsMu.Unlock()
	if l, ok := libs[path]; ok {
		f.Close()
		return l, nil
	}
	handle, err := purego.Dlopen(loadPath, purego.RTLD_NOW|purego.RTLD_LOCAL)
	if err != nil {
		f.Close()
		return nil, NewError(Internal, fmt.Sprintf("the verified Native core %s could not be loaded: %v", path, err))
	}
	l := &ffiLib{path: path, file: f}
	purego.RegisterLibFunc(&l.info, handle, "wsp_info")
	purego.RegisterLibFunc(&l.modelLoad, handle, "wsp_model_load")
	purego.RegisterLibFunc(&l.fileRun, handle, "wsp_transcribe_file_run")
	purego.RegisterLibFunc(&l.buffer, handle, "wsp_transcribe_buffer")
	purego.RegisterLibFunc(&l.samples, handle, "wsp_transcribe_samples")
	purego.RegisterLibFunc(&l.modelFree, handle, "wsp_model_free")
	purego.RegisterLibFunc(&l.stringFree, handle, "wsp_string_free")
	libs[path] = l
	return l, nil
}

// take copies a returned C string and frees it through the ABI.
func (l *ffiLib) take(p unsafe.Pointer) (string, error) {
	if p == nil {
		return "", NewError(Internal, "the Native core returned a NULL string")
	}
	n := 0
	for *(*byte)(unsafe.Add(p, n)) != 0 {
		n++
	}
	s := string(unsafe.Slice((*byte)(p), n))
	l.stringFree(p)
	return s, nil
}

// coreVersion is the version the loaded core reports. `info` is a bare object, not an envelope.
func (l *ffiLib) coreVersion() (string, error) {
	text, err := l.take(l.info())
	if err != nil {
		return "", err
	}
	var info struct {
		CoreVersion string `json:"core_version"`
	}
	if err := json.Unmarshal([]byte(text), &info); err != nil {
		return "", NewError(Internal, "the Native core returned an unreadable info: "+err.Error())
	}
	return info.CoreVersion, nil
}

// loadModel loads a model; the handle must reach freeModel.
func (l *ffiLib) loadModel(path string) (unsafe.Pointer, error) {
	p, err := cstring(path)
	if err != nil {
		return nil, NewError(ModelMissing, "the model path holds a NUL byte")
	}
	var envelope unsafe.Pointer
	model := l.modelLoad(p, &envelope)
	runtime.KeepAlive(p)
	if model == nil {
		if envelope == nil {
			return nil, NewError(Internal, "the Native core failed to load the model and said nothing")
		}
		text, terr := l.take(envelope)
		if terr != nil {
			return nil, terr
		}
		_, perr := parseEnvelope(text)
		if perr == nil {
			perr = NewError(Internal, "the Native core failed to load the model with a success envelope")
		}
		return nil, perr
	}
	return model, nil
}

func (l *ffiLib) freeModel(model unsafe.Pointer) { l.modelFree(model) }

// transcribe runs one call and returns the envelope text. audio is a path for a file input, or the
// buffer for a buffer input.
func (l *ffiLib) transcribe(model unsafe.Pointer, a Audio, optionsJSON, runJSON string, job *abortJob) (string, error) {
	opts, err1 := cstring(optionsJSON)
	run, err2 := cstring(runJSON)
	if err1 != nil || err2 != nil {
		return "", NewError(InvalidOptions, "the options hold a NUL byte")
	}
	var abort, userData uintptr
	if job != nil {
		abort, userData = abortCallback(), job.id
	}
	var out unsafe.Pointer
	switch a.kind {
	case AudioFile:
		path, err := cstring(a.path)
		if err != nil {
			return "", NewError(AudioUnreadable, "the audio path holds a NUL byte")
		}
		out = l.fileRun(model, path, opts, run, abort, userData)
		runtime.KeepAlive(path)
	case AudioBytes:
		var pin runtime.Pinner
		var data *byte
		if len(a.data) > 0 {
			data = &a.data[0]
			pin.Pin(data)
		}
		out = l.buffer(model, data, uintptr(len(a.data)), opts, run, abort, userData)
		pin.Unpin()
	case AudioSamples:
		var pin runtime.Pinner
		var data *float32
		if len(a.samples) > 0 {
			data = &a.samples[0]
			pin.Pin(data)
		}
		out = l.samples(model, data, uintptr(len(a.samples)), opts, run, abort, userData)
		pin.Unpin()
	default:
		return "", NewError(InvalidOptions, "the Audio is empty: make one with whisper.File, whisper.Bytes or whisper.Samples")
	}
	runtime.KeepAlive(opts)
	runtime.KeepAlive(run)
	return l.take(out)
}

func cstring(s string) (*byte, error) { return bytePtrFromString(s) }

func bytePtrFromString(s string) (*byte, error) {
	for i := 0; i < len(s); i++ {
		if s[i] == 0 {
			return nil, fmt.Errorf("NUL byte")
		}
	}
	b := make([]byte, len(s)+1)
	copy(b, s)
	return &b[0], nil
}

var (
	jobs     sync.Map // uintptr -> *abortJob
	nextJob  atomic.Uintptr
	callback uintptr
	cbOnce   sync.Once
)

func newAbortJob() *abortJob {
	j := &abortJob{id: nextJob.Add(1)}
	jobs.Store(j.id, j)
	return j
}

func (j *abortJob) done() { jobs.Delete(j.id) }

func abortCallback() uintptr {
	cbOnce.Do(func() {
		callback = purego.NewCallback(func(userData uintptr) uintptr {
			if j, ok := jobs.Load(userData); ok && j.(*abortJob).aborted.Load() {
				return 1
			}
			return 0
		})
	})
	return callback
}
