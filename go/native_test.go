package whisper_test

import (
	"context"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"runtime/debug"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	whisper "github.com/sussurrante/whisper-go"
)

// The tests below load the real Native core, so they need the built cdylib (`cargo build -p
// sussurrante-whisper-cdylib -p sussurrante-whisper-cli`) and the `base` model and fixture (`cargo xtask
// core fetch`); without them they skip. They load the core from target/debug through WithCoreDir, checked
// against a pin made from the files that are there (a release's pin comes from its archives, never from
// a directory). One library path is loaded per process: a second copy aborts on libomp.

func repoRoot(t *testing.T) string {
	t.Helper()
	root, err := filepath.Abs("..")
	if err != nil {
		t.Fatal(err)
	}
	return root
}

func fileSHA(t *testing.T, path string) string {
	b, err := os.ReadFile(path)
	if err != nil {
		t.Skipf("%v (cargo build -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli)", err)
	}
	h := sha256.Sum256(b)
	return hex.EncodeToString(h[:])
}

func hostIDs() (id, lib string, ok bool) {
	switch {
	case isLinux() && isAMD64():
		return "linux-x86_64-v3", "libsussurrante_whisper.so", true
	case isLinux() && isARM64():
		return "linux-arm64-v8.2", "libsussurrante_whisper.so", true
	case isDarwin() && isARM64():
		return "macos-arm64", "libsussurrante_whisper.dylib", true
	}
	return "", "", false
}

// devCore points the module at target/debug with a pin made from its files; version overrides the pinned version.
func devCore(t *testing.T, version string) (coreDir string) {
	t.Helper()
	root := repoRoot(t)
	coreDir = filepath.Join(root, "target", "debug")
	id, lib, ok := hostIDs()
	if !ok {
		t.Skip("no Native core target on this host")
	}
	libSHA := fileSHA(t, filepath.Join(coreDir, lib))
	cliSHA := fileSHA(t, filepath.Join(coreDir, "sussurrante-whisper"))
	if version == "" {
		manifest, _ := os.ReadFile(filepath.Join(root, "Cargo.toml"))
		m := regexp.MustCompile(`(?ms)\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"`).FindSubmatch(manifest)
		if m == nil {
			t.Fatal("no workspace version in Cargo.toml")
		}
		version = string(m[1])
	}
	doc := map[string]any{"schema": 1, "core_version": version, "tag": "core-v" + version, "repository": "sussurrante/whisper", "targets": map[string]any{
		id: map[string]any{"shared": map[string]any{
			"asset": "sussurrante-whisper-core-" + version + "-" + id + ".tar.gz", "sha256": strings.Repeat("0", 64), "size": 1,
			"files": map[string]string{lib: libSHA, "sussurrante-whisper": cliSHA},
		}},
	}}
	b, _ := json.Marshal(doc)
	pin := filepath.Join(t.TempDir(), "core-pin.json")
	if err := os.WriteFile(pin, b, 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("SUSSURRANTE_WHISPER_TEST_PIN", pin)
	return coreDir
}

func cacheDir() string {
	if d := os.Getenv("SUSSURRANTE_WHISPER_CACHE_DIR"); d != "" {
		return d
	}
	return filepath.Join(os.Getenv("HOME"), ".cache", "sussurrante-whisper")
}

func baseModel(t *testing.T) string {
	t.Helper()
	p := filepath.Join(cacheDir(), "models", "ggml-base.bin")
	if _, err := os.Stat(p); err != nil {
		t.Skipf("no base model (cargo xtask core fetch): %v", err)
	}
	return p
}

func fixture(t *testing.T, name string) string {
	t.Helper()
	for _, p := range []string{filepath.Join(repoRoot(t), "spec", "conformance", "fixtures", name), filepath.Join(cacheDir(), "fixtures", name)} {
		if _, err := os.Stat(p); err == nil {
			return p
		}
	}
	t.Skipf("fixture %s is neither committed nor fetched (cargo xtask core fetch)", name)
	return ""
}

func loaded(t *testing.T, opts ...whisper.Option) *whisper.Model {
	t.Helper()
	dir := devCore(t, "")
	model := baseModel(t)
	w, err := whisper.New(append([]whisper.Option{whisper.WithCoreDir(dir), whisper.WithCacheDir(t.TempDir())}, opts...)...)
	if err != nil {
		t.Fatal(err)
	}
	m, err := w.Load(model)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { m.Close() })
	return m
}

func TestTranscribeAFileEndToEnd(t *testing.T) {
	m := loaded(t, whisper.WithThreads(2))
	tr, err := m.Transcribe(context.Background(), whisper.File(fixture(t, "jfk.wav")), whisper.Options{})
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(strings.ToLower(tr.Text), "ask not what your country can do for you") || tr.Language != "en" || tr.LanguageProbability <= 0 {
		t.Errorf("%+v", tr)
	}
	if len(tr.Segments) == 0 || tr.Duration < 10*time.Second || tr.Segments[0].End > tr.Duration {
		t.Errorf("%+v", tr.Segments)
	}
	d := tr.Diagnostics
	if d.Adapter != "ffi" || d.Load == nil || d.Threads != 2 || d.Core <= 0 || d.Extra["x_wait_ms"] == nil {
		t.Errorf("%+v", d)
	}
	// The model stays loaded: the second call has no load time.
	tr2, err := m.Transcribe(context.Background(), whisper.File(fixture(t, "jfk.wav")), whisper.Options{Language: "en"})
	if err != nil || tr2.Diagnostics.Load != nil || tr2.Language != "en" || tr2.Text != tr.Text {
		t.Errorf("%+v %v", tr2, err)
	}
	// A buffer input is the same file in memory.
	raw, _ := os.ReadFile(fixture(t, "jfk.wav"))
	tr3, err := m.Transcribe(context.Background(), whisper.Bytes(raw), whisper.Options{Language: "en"})
	if err != nil || !tr3.Equal(tr2) {
		t.Errorf("%v\n%+v\n%+v", err, tr3, tr2)
	}
}

func TestErrorsFromTheCoreKeepTheirCategoryAndTheModelStaysUsable(t *testing.T) {
	m := loaded(t)
	ctx := context.Background()
	wav := whisper.File(fixture(t, "silence_5s.wav"))
	for name, c := range map[string]struct {
		audio whisper.Audio
		opts  whisper.Options
		want  error
	}{
		"threads out of range": {wav, whisper.Options{Threads: 513}, whisper.InvalidOptions},
		"a language name":      {wav, whisper.Options{Language: "english", Threads: 1}, whisper.InvalidOptions},
		"a missing file":       {whisper.File("/no/such/file.wav"), whisper.Options{Threads: 1}, whisper.AudioUnreadable},
		"junk":                 {whisper.Bytes([]byte("this is not audio at all, not even close")), whisper.Options{Threads: 1}, whisper.GroupAudio},
		"a negative count":     {wav, whisper.Options{Threads: -1}, whisper.InvalidOptions},
		"the zero Audio":       {whisper.Audio{}, whisper.Options{}, whisper.InvalidOptions},
	} {
		if _, err := m.Transcribe(ctx, c.audio, c.opts); !errors.Is(err, c.want) {
			t.Errorf("%s: %v", name, err)
		}
	}
	if _, err := m.Transcribe(ctx, wav, whisper.Options{Threads: 1}); err != nil {
		t.Errorf("the model is unusable after errors: %v", err)
	}
}

func TestTheContextCarriesTheTimeoutAndTheAbort(t *testing.T) {
	m := loaded(t)
	wav := whisper.File(fixture(t, "silence_5s.wav"))
	opts := whisper.Options{Threads: 1, Language: "en"}

	ended, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := m.Transcribe(ended, wav, opts); !errors.Is(err, whisper.Aborted) || !errors.Is(err, context.Canceled) {
		t.Errorf("a cancelled context: %v", err)
	}
	expired, cancel2 := context.WithDeadline(context.Background(), time.Now().Add(-time.Second))
	defer cancel2()
	if _, err := m.Transcribe(expired, wav, opts); !errors.Is(err, whisper.Timeout) || !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("an expired context: %v", err)
	}
	short, cancel3 := context.WithTimeout(context.Background(), time.Millisecond)
	defer cancel3()
	if _, err := m.Transcribe(short, wav, opts); !errors.Is(err, whisper.Timeout) || !errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("a 1 ms deadline: %v", err)
	}
	// A cancellation while the engine runs stops it at the next checkpoint (an encoder pass at worst).
	running, cancel4 := context.WithCancel(context.Background())
	time.AfterFunc(30*time.Millisecond, cancel4)
	started := time.Now()
	_, err := m.Transcribe(running, wav, opts)
	if !errors.Is(err, whisper.Aborted) || !errors.Is(err, context.Canceled) {
		t.Errorf("a cancellation during the run: %v (after %v)", err, time.Since(started))
	}
	// A stopped run leaves the Loaded model usable.
	if _, err := m.Transcribe(context.Background(), wav, opts); err != nil {
		t.Errorf("after a stopped run: %v", err)
	}
}

func TestWithTimeoutCoversTheWholeCall(t *testing.T) {
	m := loaded(t, whisper.WithTimeout(time.Millisecond))
	if _, err := m.Transcribe(context.Background(), whisper.File(fixture(t, "silence_5s.wav")), whisper.Options{Language: "en"}); !errors.Is(err, whisper.Timeout) {
		t.Errorf("%v", err)
	}
	zero := loaded(t, whisper.WithTimeout(0))
	if _, err := zero.Transcribe(context.Background(), whisper.File(fixture(t, "silence_5s.wav")), whisper.Options{}); !errors.Is(err, whisper.InvalidOptions) {
		t.Errorf("a zero Timeout: %v", err)
	}
	none := loaded(t, whisper.WithThreads(0))
	if _, err := none.Transcribe(context.Background(), whisper.File(fixture(t, "silence_5s.wav")), whisper.Options{}); !errors.Is(err, whisper.InvalidOptions) {
		t.Errorf("a zero thread count: %v", err)
	}
}

func TestAModelIsSafeForConcurrentUseAndCloseIsIdempotent(t *testing.T) {
	m := loaded(t)
	wav := whisper.File(fixture(t, "silence_5s.wav"))
	var wg sync.WaitGroup
	errs := make(chan error, 4)
	for i := 0; i < 4; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			_, err := m.Transcribe(context.Background(), wav, whisper.Options{Threads: 1, Language: "en"})
			errs <- err
		}()
	}
	wg.Wait()
	close(errs)
	for err := range errs {
		if err != nil {
			t.Error(err)
		}
	}
	// Calls queue behind each other, and the wait counts against the deadline.
	hold := make(chan struct{})
	go func() {
		m.Transcribe(context.Background(), wav, whisper.Options{Threads: 1, Language: "en"})
		close(hold)
	}()
	time.Sleep(20 * time.Millisecond)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Millisecond)
	defer cancel()
	if _, err := m.Transcribe(ctx, wav, whisper.Options{Threads: 1}); !errors.Is(err, whisper.Timeout) {
		t.Errorf("a queued call whose deadline passes while it waits: %v", err)
	}
	<-hold
	if err := m.Close(); err != nil {
		t.Fatal(err)
	}
	if err := m.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := m.Transcribe(context.Background(), wav, whisper.Options{}); !errors.Is(err, whisper.InvalidOptions) {
		t.Errorf("after Close: %v", err)
	}
}

func TestACoreOfAnotherVersionIsRefusedBeforeAnyModelLoads(t *testing.T) {
	dir := devCore(t, "9.9.9")
	w, _ := whisper.New(whisper.WithCoreDir(dir))
	_, err := w.Load(baseModel(t))
	if !errors.Is(err, whisper.CoreVersionMismatch) || !errors.Is(err, whisper.GroupNativeCore) || !strings.Contains(err.Error(), "9.9.9") {
		t.Errorf("%v", err)
	}
}

func TestAChangedLibraryIsCaughtOnEveryLoad(t *testing.T) {
	dir := devCore(t, "")
	_, lib, _ := hostIDs()
	copyDir := t.TempDir()
	for _, n := range []string{lib, "sussurrante-whisper"} {
		b, _ := os.ReadFile(filepath.Join(dir, n))
		os.WriteFile(filepath.Join(copyDir, n), b, 0o755)
	}
	b, _ := os.ReadFile(filepath.Join(copyDir, lib))
	b[0] ^= 0xff
	os.WriteFile(filepath.Join(copyDir, lib), b, 0o755)
	w, _ := whisper.New(whisper.WithCoreDir(copyDir))
	if _, err := w.Load(baseModel(t)); !errors.Is(err, whisper.CoreVerificationFailed) {
		t.Errorf("%v", err)
	}
}

// The CPU check comes before dlopen: with a feature hidden, a real run of this very binary says
// cpu_unsupported and never maps the library (libomp's runtime would otherwise announce itself).
func TestACpuBelowTheBaselineIsRefusedBeforeTheLibraryIsMapped(t *testing.T) {
	if _, _, ok := hostIDs(); !ok || !isLinux() {
		t.Skip("the CPU pre-check is Linux's")
	}
	dir := devCore(t, "")
	cmd := exec.Command(os.Args[0], "-test.run=^TestHelperLoad$")
	cmd.Env = append(os.Environ(), "WHISPER_HELPER_LOAD=1", "WHISPER_HELPER_CORE_DIR="+dir, "SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES=avx2,fma,dotprod", "WHISPER_HELPER_MODEL="+baseModel(t))
	out, _ := cmd.CombinedOutput()
	if !strings.Contains(string(out), "cpu_unsupported") {
		t.Errorf("%s", out)
	}
}

func TestHelperLoad(t *testing.T) {
	if os.Getenv("WHISPER_HELPER_LOAD") == "" {
		t.Skip("a helper process of another test")
	}
	w, _ := whisper.New(whisper.WithCoreDir(os.Getenv("WHISPER_HELPER_CORE_DIR")))
	_, err := w.Load(os.Getenv("WHISPER_HELPER_MODEL"))
	maps, _ := os.ReadFile("/proc/self/maps")
	mapped := strings.Contains(string(maps), "libsussurrante_whisper")
	t.Logf("category=%v mapped=%v", err, mapped)
	if !errors.Is(err, whisper.CpuUnsupported) || mapped {
		t.Fatalf("cpu_unsupported expected, library mapped: %v / %v", err, mapped)
	}
	os.Stdout.WriteString("cpu_unsupported before dlopen\n")
}

// TestLoadsACoreInstalledByAnotherSDK is the Go half of the interop check (tests/interop.sh): the PHP
// SDK's CLI installed the core into WHISPER_INTEROP_CACHE, and Go, which has no core directory, finds
// it there by the shared layout, verifies it against the pin (SUSSURRANTE_WHISPER_TEST_PIN), loads it
// and transcribes.
func TestLoadsACoreInstalledByAnotherSDK(t *testing.T) {
	root := os.Getenv("WHISPER_INTEROP_CACHE")
	if root == "" {
		t.Skip("run by tests/interop.sh")
	}
	w, err := whisper.New(whisper.WithCacheDir(root))
	if err != nil {
		t.Fatal(err)
	}
	if st := w.Core().Status(); st.State != whisper.CoreInstalled {
		t.Fatalf("%+v", st)
	}
	m, err := w.Load(baseModel(t))
	if err != nil {
		t.Fatal(err)
	}
	defer m.Close()
	tr, err := m.Transcribe(context.Background(), whisper.File(fixture(t, "silence_5s.wav")), whisper.Options{Language: "en", Threads: 1})
	if err != nil || tr.Duration != 5*time.Second {
		t.Fatalf("%+v %v", tr, err)
	}
}

// wavSamples reads a 16 kHz mono signed 16-bit PCM WAV: the data chunk (walking past other chunks and
// their padding byte), each sample s as s/32768.0, the value the core's own WAV decoder produces.
func wavSamples(t *testing.T, path string) []float32 {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil || len(b) < 12 {
		t.Fatalf("%s: %v", path, err)
	}
	for pos := 12; pos+8 <= len(b); {
		size := int(binary.LittleEndian.Uint32(b[pos+4:]))
		if string(b[pos:pos+4]) == "data" {
			end := min(pos+8+size, len(b))
			data := b[pos+8 : end]
			out := make([]float32, len(data)/2)
			for i := range out {
				out[i] = float32(int16(binary.LittleEndian.Uint16(data[2*i:]))) / 32768
			}
			return out
		}
		pos += 8 + size + size%2
	}
	t.Fatalf("%s has no data chunk", path)
	return nil
}

func TestTheSamplesInputGivesTheFilesTranscriptExactly(t *testing.T) {
	m := loaded(t)
	ctx := context.Background()
	opts := whisper.Options{Language: "en", Threads: 2}
	file, err := m.Transcribe(ctx, whisper.File(fixture(t, "jfk.wav")), opts)
	if err != nil {
		t.Fatal(err)
	}
	samples := wavSamples(t, fixture(t, "jfk.wav"))
	a := whisper.Samples(samples)
	if a.Kind() != whisper.AudioSamples || a.Len() != len(samples) {
		t.Errorf("kind %v, len %d", a.Kind(), a.Len())
	}
	got, err := m.Transcribe(ctx, a, opts)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Equal(file) || got.Diagnostics.Decoder != "samples" {
		t.Errorf("the samples input differs from the file's:\n%+v\n%+v (decoder %q)", got, file, got.Diagnostics.Decoder)
	}
	// Zero samples is an empty transcript, not an error and not a NULL dereference.
	empty, err := m.Transcribe(ctx, whisper.Samples(nil), opts)
	if err != nil || empty.Duration != 0 || len(empty.Segments) != 0 {
		t.Errorf("%+v %v", empty, err)
	}
	// A sample that is not a finite number is audio_corrupt.
	if _, err := m.Transcribe(ctx, whisper.Samples([]float32{0, float32(math.NaN())}), opts); !errors.Is(err, whisper.AudioCorrupt) {
		t.Errorf("NaN: %v", err)
	}
}

func rssBytes() int64 {
	b, err := os.ReadFile("/proc/self/statm")
	if err != nil {
		return -1
	}
	f := strings.Fields(string(b))
	if len(f) < 2 {
		return -1
	}
	pages, _ := strconv.ParseInt(f[1], 10, 64)
	return pages * int64(os.Getpagesize())
}

// 200 jobs through one model leave no callback state behind and no growth in the Go heap or the
// process (#26 Q12). The input is a 50 ms samples input: the whole call path runs, without an engine
// pass, so 200 of them take no time.
func TestTwoHundredJobsLeaveNoCallbackStateAndMemoryFlat(t *testing.T) {
	m := loaded(t)
	ctx := context.Background()
	samples := make([]float32, 800)
	run := func(n int) {
		for range n {
			tr, err := m.Transcribe(ctx, whisper.Samples(samples), whisper.Options{Threads: 1})
			if err != nil || tr.Duration != 50*time.Millisecond {
				t.Fatalf("%+v %v", tr, err)
			}
		}
	}
	measure := func() (heap uint64, rss int64) {
		runtime.GC()
		debug.FreeOSMemory()
		var ms runtime.MemStats
		runtime.ReadMemStats(&ms)
		return ms.HeapAlloc, rssBytes()
	}
	run(20) // warm up: first use of the callback, the pools and the allocator
	heap0, rss0 := measure()
	run(200)
	heap1, rss1 := measure()
	if n := whisper.ActiveJobs(); n != 0 {
		t.Errorf("%d jobs are still registered after 220 calls", n)
	}
	if grew := int64(heap1) - int64(heap0); grew > 2<<20 {
		t.Errorf("the Go heap grew by %d bytes over 200 jobs", grew)
	}
	if rss0 >= 0 && rss1-rss0 > 16<<20 {
		t.Errorf("the process grew by %d bytes over 200 jobs", rss1-rss0)
	}
}
