package laravelwhisper_test

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"testing"
	"time"

	whisper "github.com/sussurrante/whisper-go"
	laravel "go.laravel.com"
	"go.laravel.com/ai"
	"go.laravel.com/laraveltest"

	laravelwhisper "github.com/sussurrante/whisper-laravel-go"
)

// These tests run the real Native core inside a minimal laravel.App. They need the built cdylib and
// CLI (`cargo build -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli`, in the repository root)
// and a model and fixture (`cargo xtask core fetch --model tiny`). Without them they skip, unless
// SUSSURRANTE_WHISPER_REQUIRE_CORE is set (CI sets it), when they fail. The core is loaded from
// target/debug (or SUSSURRANTE_WHISPER_TEST_CORE_DIR) through WithCoreDir, checked against a pin made
// from the files that are there, as the Go module's own tests do. The model is given by path.

func missing(t *testing.T, format string, args ...any) {
	t.Helper()
	if os.Getenv("SUSSURRANTE_WHISPER_REQUIRE_CORE") != "" {
		t.Fatalf("the real core is required here (SUSSURRANTE_WHISPER_REQUIRE_CORE): "+format, args...)
	}
	t.Skipf(format, args...)
}

func sha(t *testing.T, path string) string {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil {
		missing(t, "%v (cargo build -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli)", err)
	}
	h := sha256.Sum256(b)
	return hex.EncodeToString(h[:])
}

func target() (id, lib string, ok bool) {
	arm := runtime.GOARCH == "arm64"
	switch {
	case runtime.GOOS == "linux" && runtime.GOARCH == "amd64":
		return "linux-x86_64-v3", "libsussurrante_whisper.so", true
	case runtime.GOOS == "linux" && arm:
		return "linux-arm64-v8.2", "libsussurrante_whisper.so", true
	case runtime.GOOS == "darwin" && arm:
		return "macos-arm64", "libsussurrante_whisper.dylib", true
	}
	return "", "", false
}

// realProvider is a Provider over the real core, the cache and the pin set up for this test.
func realProvider(t *testing.T) (*laravelwhisper.Provider, string) {
	t.Helper()
	root, _ := filepath.Abs("..")
	coreDir := os.Getenv("SUSSURRANTE_WHISPER_TEST_CORE_DIR")
	if coreDir == "" {
		coreDir = filepath.Join(root, "target", "debug")
	}
	id, lib, ok := target()
	if !ok {
		t.Skip("no Native core target on this host")
	}
	libSHA, cliSHA := sha(t, filepath.Join(coreDir, lib)), sha(t, filepath.Join(coreDir, "sussurrante-whisper"))
	manifest, err := os.ReadFile(filepath.Join(root, "Cargo.toml"))
	if err != nil {
		missing(t, "no workspace Cargo.toml: %v", err)
	}
	m := regexp.MustCompile(`(?ms)\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"`).FindSubmatch(manifest)
	if m == nil {
		t.Fatal("no workspace version in Cargo.toml")
	}
	version := string(m[1])
	pinDoc, _ := json.Marshal(map[string]any{"schema": 1, "core_version": version, "tag": "core-v" + version, "repository": "sussurrante/whisper", "targets": map[string]any{
		id: map[string]any{"shared": map[string]any{
			"asset": "sussurrante-whisper-core-" + version + "-" + id + ".tar.gz", "sha256": strings.Repeat("0", 64), "size": 1,
			"files": map[string]string{lib: libSHA, "sussurrante-whisper": cliSHA},
		}},
	}})
	pin := filepath.Join(t.TempDir(), "core-pin.json")
	if err := os.WriteFile(pin, pinDoc, 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("SUSSURRANTE_WHISPER_TEST_PIN", pin)

	cache := os.Getenv("SUSSURRANTE_WHISPER_CACHE_DIR")
	if cache == "" {
		cache = filepath.Join(os.Getenv("HOME"), ".cache", "sussurrante-whisper")
	}
	model := filepath.Join(cache, "models", "ggml-tiny.bin")
	fixture := filepath.Join(cache, "fixtures", "jfk.wav")
	for _, f := range []string{model, fixture} {
		if _, err := os.Stat(f); err != nil {
			missing(t, "%v (cargo xtask core fetch --model tiny)", err)
		}
	}
	w, err := whisper.New(whisper.WithCoreDir(coreDir), whisper.WithCacheDir(t.TempDir()), whisper.WithThreads(2))
	if err != nil {
		t.Fatal(err)
	}
	p := laravelwhisper.New(laravelwhisper.WithWhisper(w))
	t.Cleanup(func() { _ = p.Close() })
	return p, model + "|" + fixture
}

func split(s string) (model, fixture string) {
	model, fixture, _ = strings.Cut(s, "|")
	return
}

// A Laravel Go app transcribes a fixture through the provider, selected by AI_TRANSCRIPTION_PROVIDER,
// with the real Native core and no service.
func TestRealCoreTranscribesTheFixtureByName(t *testing.T) {
	p, mf := realProvider(t)
	model, fixture := split(mf)
	c := laraveltest.New(t, laravel.Options{Packages: []laravel.Package{p}}, laraveltest.Env(map[string]string{"AI_TRANSCRIPTION_PROVIDER": "whisper"}))

	res, err := ai.Transcribe(ai.FromPath(fixture)).Model(model).Language("en").Run(c.Context())
	if err != nil {
		t.Fatalf("Run: %v", err)
	}
	if !strings.Contains(strings.ToLower(res.Text), "ask not what your country") {
		t.Errorf("text = %q", res.Text)
	}
	if res.Provider != "whisper" || len(res.Segments) == 0 || res.Usage.AudioSeconds == nil || *res.Usage.AudioSeconds < 10 {
		t.Errorf("response = %+v", res)
	}
}

// A request timeout shorter than the job gives the timeout error, which fails over to the next provider;
// with no next provider the caller gets the wrapped error, the language package's one inside it.
func TestRealCoreRequestTimeoutIsTheTimeoutError(t *testing.T) {
	p, mf := realProvider(t)
	model, fixture := split(mf)
	c := laraveltest.New(t, laravel.Options{Packages: []laravel.Package{p}})

	_, err := ai.Transcribe(ai.FromPath(fixture)).Model(model).Timeout(20 * time.Millisecond).Provider(ai.Provider("whisper")).Run(c.Context())
	var pe *ai.ProviderError
	if !errors.Is(err, whisper.Timeout) || !errors.As(err, &pe) || !pe.Retryable {
		t.Fatalf("err = %v", err)
	}

	var order []string
	res, err := ai.Transcribe(ai.FromPath(fixture)).Model(model).Timeout(20*time.Millisecond).
		Failover(ai.Provider("whisper"), ai.CustomService("hosted", other{"hosted", nil, &order})).Run(c.Context())
	if err != nil || res.Text != "hosted" {
		t.Fatalf("res=%+v err=%v", res, err)
	}

	// The model then transcribes with no limit, in the same app.
	if _, err := ai.Transcribe(ai.FromPath(fixture)).Model(model).Language("en").Timeout(0).Provider(ai.Provider("whisper")).Run(c.Context()); err != nil {
		t.Fatalf("after the timeout: %v", err)
	}
}
