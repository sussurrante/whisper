package whisper

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
)

// release is a synthetic Native core release for this host's target: a library and a CLI that are
// only bytes (nothing here loads them), the archive, and the pin file that names them.
type release struct {
	target  target
	files   map[string][]byte
	archive []byte
	pin     string
}

func sum(b []byte) string { h := sha256.Sum256(b); return hex.EncodeToString(h[:]) }

func newRelease(t *testing.T) *release {
	t.Helper()
	tg, err := hostTarget()
	if err != nil {
		t.Skipf("this host has no Native core target: %v", err)
	}
	r := &release{target: tg, files: map[string][]byte{
		libraryFor(tg.id): bytes.Repeat([]byte("lib!"), 3000),
		cliName:           []byte("#!/bin/sh\necho cli\n"),
		"LICENSE":         []byte("MIT"),
	}}
	var raw bytes.Buffer
	tw := tar.NewWriter(&raw)
	for _, n := range []string{cliName, libraryFor(tg.id), "LICENSE"} {
		tw.WriteHeader(&tar.Header{Name: n, Mode: 0o600, Size: int64(len(r.files[n])), Typeflag: tar.TypeReg})
		tw.Write(r.files[n])
	}
	tw.Close()
	var out bytes.Buffer
	zw := gzip.NewWriter(&out)
	zw.Write(raw.Bytes())
	zw.Close()
	r.archive = out.Bytes()
	asset := "sussurrante-whisper-core-1.2.3-" + tg.id + ".tar.gz"
	doc := map[string]any{"schema": 1, "core_version": "1.2.3", "tag": "core-v1.2.3", "repository": "o/n", "targets": map[string]any{
		tg.id: map[string]any{"shared": map[string]any{"asset": asset, "sha256": sum(r.archive), "size": len(r.archive), "files": map[string]string{
			libraryFor(tg.id): sum(r.files[libraryFor(tg.id)]), cliName: sum(r.files[cliName]),
		}}},
	}}
	b, _ := json.Marshal(doc)
	r.pin = filepath.Join(t.TempDir(), "core-pin.json")
	os.WriteFile(r.pin, b, 0o600)
	t.Setenv(pinEnv, r.pin)
	return r
}

// serve answers the release's archive at the URL the pin builds, counting requests; mutate may damage
// what is sent.
func (r *release) serve(t *testing.T, requests *atomic.Int32, handler func(w http.ResponseWriter, body []byte) bool) string {
	t.Helper()
	asset := "sussurrante-whisper-core-1.2.3-" + r.target.id + ".tar.gz"
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, req *http.Request) {
		requests.Add(1)
		if req.URL.Path != "/prefix/o/n/releases/download/core-v1.2.3/"+asset {
			http.NotFound(w, req)
			return
		}
		if handler != nil && handler(w, r.archive) {
			return
		}
		w.Write(r.archive)
	}))
	t.Cleanup(srv.Close)
	return srv.URL + "/prefix"
}

func newWhisper(t *testing.T, opts ...Option) (*Whisper, string) {
	t.Helper()
	root := t.TempDir()
	w, err := New(append([]Option{WithCacheDir(root)}, opts...)...)
	if err != nil {
		t.Fatal(err)
	}
	return w, root
}

func installedDir(root string, r *release) string {
	return filepath.Join(root, "core", "1.2.3", r.target.id)
}

func TestInstallFetchesVerifiesAndUnpacksIntoThePHPLayout(t *testing.T) {
	r := newRelease(t)
	var requests atomic.Int32
	w, root := newWhisper(t, WithMirror(r.serve(t, &requests, nil)))
	var last, total int64
	if err := w.Core().Install(context.Background(), func(done, tot int64) { last, total = done, tot }); err != nil {
		t.Fatal(err)
	}
	if requests.Load() != 1 {
		t.Errorf("%d requests, want exactly one GET", requests.Load())
	}
	if last != int64(len(r.archive)) || total != last {
		t.Errorf("progress ended at %d of %d", last, total)
	}
	dir := installedDir(root, r)
	for name, want := range r.files {
		got, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil || !bytes.Equal(got, want) {
			t.Errorf("%s: %v", name, err)
		}
	}
	if st, _ := os.Stat(filepath.Join(dir, cliName)); st.Mode().Perm() != 0o755 {
		t.Errorf("the CLI is %v", st.Mode())
	}
	if st, _ := os.Stat(filepath.Join(dir, libraryFor(r.target.id))); st.Mode().Perm() != 0o644 {
		t.Errorf("the library is %v", st.Mode())
	}
	entries, _ := os.ReadDir(filepath.Dir(dir))
	for _, e := range entries {
		if strings.Contains(e.Name(), ".download-") || strings.Contains(e.Name(), ".staging-") {
			t.Errorf("scratch left behind: %s", e.Name())
		}
	}
	st := w.Core().Status()
	if st.State != CoreInstalled || st.Version != "1.2.3" || st.Target != r.target.id || st.Directory != dir || st.Err != nil {
		t.Errorf("%+v", st)
	}
}

func TestInstallIsIdempotentAndMakesNoRequestWhenItVerifies(t *testing.T) {
	r := newRelease(t)
	var requests atomic.Int32
	w, _ := newWhisper(t, WithMirror(r.serve(t, &requests, nil)))
	for i := 0; i < 2; i++ {
		if err := w.Core().Install(context.Background(), nil); err != nil {
			t.Fatal(err)
		}
	}
	if requests.Load() != 1 {
		t.Errorf("%d requests across two installs", requests.Load())
	}
}

func TestInstallReplacesATamperedLibrary(t *testing.T) {
	r := newRelease(t)
	var requests atomic.Int32
	w, root := newWhisper(t, WithMirror(r.serve(t, &requests, nil)))
	if err := w.Core().Install(context.Background(), nil); err != nil {
		t.Fatal(err)
	}
	lib := filepath.Join(installedDir(root, r), libraryFor(r.target.id))
	os.WriteFile(lib, []byte("tampered"), 0o644)
	if st := w.Core().Status(); st.State != CoreCorrupt || !errors.Is(st.Err, CoreVerificationFailed) {
		t.Fatalf("%+v", st)
	}
	if err := w.Core().Install(context.Background(), nil); err != nil {
		t.Fatal(err)
	}
	if got, _ := os.ReadFile(lib); !bytes.Equal(got, r.files[libraryFor(r.target.id)]) {
		t.Error("the library was not replaced")
	}
	if requests.Load() != 2 {
		t.Errorf("%d requests", requests.Load())
	}
}

func TestInstallFailuresLeaveNothingUnderTheFinalName(t *testing.T) {
	r := newRelease(t)
	flip := func(w http.ResponseWriter, body []byte) bool {
		b := append([]byte{}, body...)
		b[100] ^= 0xff
		w.Write(b)
		return true
	}
	cut := func(w http.ResponseWriter, body []byte) bool {
		w.Header().Set("Content-Length", "99999")
		w.Write(body[:100])
		if f, ok := w.(http.Flusher); ok {
			f.Flush()
		}
		panic(http.ErrAbortHandler)
	}
	tooMuch := func(w http.ResponseWriter, body []byte) bool {
		w.Write(append(append([]byte{}, body...), 0))
		return true
	}
	notFound := func(w http.ResponseWriter, body []byte) bool { http.NotFound(w, nil); return true }
	for name, c := range map[string]struct {
		h    func(http.ResponseWriter, []byte) bool
		want Category
	}{
		"a flipped byte": {flip, CoreVerificationFailed}, "an interrupted transfer": {cut, DownloadFailed},
		"more than the pin lists": {tooMuch, CoreVerificationFailed}, "a 404": {notFound, DownloadFailed},
	} {
		var requests atomic.Int32
		w, root := newWhisper(t, WithMirror(r.serve(t, &requests, c.h)))
		err := w.Core().Install(context.Background(), nil)
		if !errors.Is(err, c.want) {
			t.Errorf("%s: %v", name, err)
		}
		if requests.Load() != 1 {
			t.Errorf("%s: %d requests (no retry, no probe)", name, requests.Load())
		}
		dir := installedDir(root, r)
		if _, serr := os.Stat(dir); serr == nil {
			t.Errorf("%s: %s exists", name, dir)
		}
		left, _ := os.ReadDir(filepath.Dir(dir))
		for _, e := range left {
			if !strings.HasSuffix(e.Name(), ".lock") {
				t.Errorf("%s: left %s", name, e.Name())
			}
		}
	}
}

func TestInstallRefusesAnArchiveThatDoesNotMatchThePinsFileList(t *testing.T) {
	r := newRelease(t)
	// The archive is intact but one of its files is not what the pin lists for it.
	pinned := r.files[cliName]
	r.files[cliName] = []byte("another cli")
	rr := *r
	_ = pinned
	var raw bytes.Buffer
	tw := tar.NewWriter(&raw)
	for _, n := range []string{cliName, libraryFor(r.target.id)} {
		tw.WriteHeader(&tar.Header{Name: n, Mode: 0o600, Size: int64(len(r.files[n])), Typeflag: tar.TypeReg})
		tw.Write(r.files[n])
	}
	tw.Close()
	var out bytes.Buffer
	zw := gzip.NewWriter(&out)
	zw.Write(raw.Bytes())
	zw.Close()
	// Re-pin the archive itself so only the inner file differs from its listed hash.
	doc, _ := os.ReadFile(r.pin)
	var m map[string]any
	json.Unmarshal(doc, &m)
	shared := m["targets"].(map[string]any)[r.target.id].(map[string]any)["shared"].(map[string]any)
	shared["sha256"], shared["size"] = sum(out.Bytes()), len(out.Bytes())
	shared["files"].(map[string]any)[cliName] = sum([]byte("the cli the pin expects"))
	b, _ := json.Marshal(m)
	os.WriteFile(r.pin, b, 0o600)
	rr.archive = out.Bytes()
	var requests atomic.Int32
	w, root := newWhisper(t, WithMirror(rr.serve(t, &requests, nil)))
	err := w.Core().Install(context.Background(), nil)
	if !errors.Is(err, CoreVerificationFailed) || !strings.Contains(err.Error(), "nothing was installed") {
		t.Errorf("%v", err)
	}
	if _, serr := os.Stat(installedDir(root, r)); serr == nil {
		t.Error("something was installed")
	}
}

func TestInstallWithACoreDirectoryDownloadsNothingAndVerifiesIt(t *testing.T) {
	r := newRelease(t)
	dir := t.TempDir()
	for n, b := range r.files {
		os.WriteFile(filepath.Join(dir, n), b, 0o755)
	}
	var requests atomic.Int32
	w, _ := newWhisper(t, WithMirror(r.serve(t, &requests, nil)), WithCoreDir(dir))
	if err := w.Core().Install(context.Background(), nil); err != nil || requests.Load() != 0 {
		t.Errorf("%v, %d requests", err, requests.Load())
	}
	os.WriteFile(filepath.Join(dir, libraryFor(r.target.id)), []byte("x"), 0o755)
	if err := w.Core().Install(context.Background(), nil); !errors.Is(err, CoreVerificationFailed) || requests.Load() != 0 {
		t.Errorf("a core directory that does not verify is an error, never replaced: %v", err)
	}
}

func TestInstallEndsWithItsContext(t *testing.T) {
	r := newRelease(t)
	var requests atomic.Int32
	w, _ := newWhisper(t, WithMirror(r.serve(t, &requests, nil)))
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	err := w.Core().Install(ctx, nil)
	if !errors.Is(err, Aborted) || !errors.Is(err, context.Canceled) || requests.Load() != 0 {
		t.Errorf("%v (%d requests)", err, requests.Load())
	}
}

func TestStatusNamesWhatIsWrongWithoutSideEffects(t *testing.T) {
	r := newRelease(t)
	w, root := newWhisper(t)
	if st := w.Core().Status(); st.State != CoreMissing || !errors.Is(st.Err, CoreNotInstalled) || !strings.Contains(st.Err.Error(), installCommand) {
		t.Errorf("%+v", st)
	}
	if _, err := os.Stat(filepath.Join(root, "core")); err == nil {
		t.Error("Status created a directory")
	}
	dir := installedDir(root, r)
	os.MkdirAll(dir, 0o755)
	os.Symlink("/etc/passwd", filepath.Join(dir, cliName))
	os.WriteFile(filepath.Join(dir, libraryFor(r.target.id)), r.files[libraryFor(r.target.id)], 0o644)
	if st := w.Core().Status(); st.State != CoreCorrupt {
		t.Errorf("a symlink is never trusted: %+v", st)
	}
	t.Setenv(pinEnv, "")
	if st := w.Core().Status(); st.State != CoreUnpinned {
		t.Errorf("%+v", st)
	}
}

// Nothing is opened, mapped or loaded before the target and the files are right: a library that is
// not even an ELF object reaches dlopen only after the hash matched.
func TestEveryRefusalComesBeforeTheLibraryIsOpened(t *testing.T) {
	r := newRelease(t)
	w, root := newWhisper(t)
	if _, err := w.Load("/no/such/model.bin"); !errors.Is(err, ModelMissing) {
		t.Errorf("the model is resolved first: %v", err)
	}
	model := filepath.Join(t.TempDir(), "m.bin")
	os.WriteFile(model, []byte("not a model"), 0o600)

	if _, err := w.Load(model); !errors.Is(err, CoreNotInstalled) || !strings.Contains(err.Error(), installCommand) {
		t.Errorf("missing core: %v", err)
	}
	dir := installedDir(root, r)
	os.MkdirAll(dir, 0o755)
	lib := filepath.Join(dir, libraryFor(r.target.id))
	os.WriteFile(lib, []byte("this is not a shared object"), 0o644)
	if _, err := w.Load(model); !errors.Is(err, CoreVerificationFailed) {
		t.Errorf("changed library: %v", err)
	}
	// A matching, non-ELF library: dlopen is reached, and only then does it fail.
	os.WriteFile(lib, r.files[libraryFor(r.target.id)], 0o644)
	if _, err := w.Load(model); !errors.Is(err, AdapterUnavailable) {
		t.Errorf("a verified library that cannot be loaded: %v", err)
	}
	// A CPU below the baseline is refused before the (otherwise loadable) library is touched.
	t.Setenv(hideEnv, "fma")
	os.WriteFile(lib, []byte("changed again"), 0o644)
	if r.target.os == "linux" {
		if _, err := w.Load(model); !errors.Is(err, CpuUnsupported) {
			t.Errorf("cpu below the baseline: %v", err)
		}
	}
}
