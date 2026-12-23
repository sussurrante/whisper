// The Go module's conformance driver (ADR 0008).
//
// Runs the conformance cases through github.com/sussurrante/whisper-go's public API (the FFI adapter,
// through purego) and writes one JSON line per case, unjudged: `cargo xtask conformance go` runs it and
// judges the output with the comparator.
//
//	conformance-driver --cases DIR --fixtures DIR --registry registry.json --core-dir DIR --out FILE.jsonl
//	                   [--mirror URL --cache-roots DIR]
//
// manifest.json is the module's conformance manifest: adapter `ffi`, and the `core_install` surface. Slice
// limits (#62):
//   - Models. The module has no registry or model cache yet (#63), so the driver maps a case's registry ID
//     to the tooling's flat cache (SUSSURRANTE_WHISPER_CACHE_DIR/models/<file>, SHA-256 checked against
//     the registry) and loads that path as a Custom model. That cache is not the module's model cache.
//   - Model management. Every `models` case is an `environment` skip (no model management yet).
//   - Surfaces. `samples` and `abort` are not declared: their cases are `not_applicable`.
//   - Core. Transcription cases load the core from --core-dir (WithCoreDir, checked against the pin that
//     SUSSURRANTE_WHISPER_TEST_PIN names). A core-install case runs in its own cache root
//     (<cache-roots>/<case id>) against the mirror's per-case URL, with no core directory.
package main

import (
	"context"
	"crypto/sha256"
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"time"

	whisper "github.com/sussurrante/whisper-go"
)

//go:embed manifest.json
var manifestJSON []byte

const (
	pkg     = "go"
	adapter = "ffi"
)

type args struct {
	cases, fixtures, registry, coreDir, out, mirror, cacheRoots string
}

type testCase struct {
	ID       string                     `json:"id"`
	Op       string                     `json:"op"`
	Requires []string                   `json:"requires"`
	Input    map[string]any             `json:"input"`
	Options  map[string]json.RawMessage `json:"options"`
	Run      map[string]json.RawMessage `json:"run"`
}

func fail(format string, a ...any) {
	fmt.Fprintf(os.Stderr, "go conformance driver: "+format+"\n", a...)
	os.Exit(1)
}

func main() {
	// A host's OpenMP thread caps would move the engine's output, and a run states its own `threads`
	// (spec/conformance.md). `cargo xtask conformance` also scrubs them from the process it spawns:
	// that is what reaches the C library's own environment.
	// Core-install cases find the core only where an install puts it, whatever the environment says.
	os.Unsetenv("SUSSURRANTE_WHISPER_CORE_DIR")
	for _, v := range []string{"OMP_THREAD_LIMIT", "KMP_ALL_THREADS", "KMP_DEVICE_THREAD_LIMIT", "OMP_MAX_ACTIVE_LEVELS"} {
		os.Unsetenv(v)
	}
	var a args
	flag.StringVar(&a.cases, "cases", "", "the cases directory")
	flag.StringVar(&a.fixtures, "fixtures", "", "the fixtures directory")
	flag.StringVar(&a.registry, "registry", "", "spec/registry.json")
	flag.StringVar(&a.coreDir, "core-dir", "", "the directory of the Native core transcription cases load")
	flag.StringVar(&a.out, "out", "", "the JSONL file to write")
	flag.StringVar(&a.mirror, "mirror", "", "the fake mirror's URL")
	flag.StringVar(&a.cacheRoots, "cache-roots", "", "the per-case cache roots")
	flag.Parse()
	for name, v := range map[string]string{"--cases": a.cases, "--fixtures": a.fixtures, "--registry": a.registry, "--core-dir": a.coreDir, "--out": a.out} {
		if v == "" {
			fail("%s is required", name)
		}
	}
	if (a.mirror == "") != (a.cacheRoots == "") {
		fail("--mirror and --cache-roots go together")
	}
	if err := run(a); err != nil {
		fail("%v", err)
	}
}

func readJSON(path string, into any) error {
	b, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	return json.Unmarshal(b, into)
}

func run(a args) error {
	var manifest struct{ Surfaces []string }
	if err := json.Unmarshal(manifestJSON, &manifest); err != nil {
		return err
	}
	var registry struct {
		Models []struct {
			ID     string `json:"id"`
			SHA256 string `json:"sha256"`
			Source struct {
				File string `json:"file"`
			} `json:"source"`
		} `json:"models"`
	}
	if err := readJSON(a.registry, &registry); err != nil {
		return err
	}
	var files []string
	err := filepath.WalkDir(a.cases, func(p string, d fs.DirEntry, err error) error {
		if err == nil && !d.IsDir() && strings.HasSuffix(p, ".json") {
			files = append(files, p)
		}
		return err
	})
	if err != nil {
		return err
	}
	sort.Strings(files)
	d := &driver{args: a, declared: manifest.Surfaces, loaded: map[string]*whisper.Model{}}
	d.modelPath = func(id string) (string, error) {
		for _, m := range registry.Models {
			if m.ID != id {
				continue
			}
			path := filepath.Join(devCache(), "models", m.Source.File)
			got, err := fileSHA(path)
			if err != nil {
				return "", fmt.Errorf("%v (cargo xtask core fetch)", err)
			}
			if got != m.SHA256 {
				return "", fmt.Errorf("model '%s' at %s has SHA-256 %s, but the registry says %s", id, path, got, m.SHA256)
			}
			return path, nil
		}
		return "", fmt.Errorf("model '%s' is not in the registry", id)
	}
	var out strings.Builder
	for _, f := range files {
		var c testCase
		if err := readJSON(f, &c); err != nil {
			return fmt.Errorf("%s: %v", f, err)
		}
		if c.Op == "" {
			c.Op = "transcribe"
		}
		line, err := d.runCase(c)
		if err != nil {
			return err
		}
		out.WriteString(line + "\n")
	}
	if err := os.MkdirAll(filepath.Dir(a.out), 0o777); err != nil {
		return err
	}
	return os.WriteFile(a.out, []byte(out.String()), 0o666)
}

// devCache is the tooling's flat dev cache (`cargo xtask core fetch`), not a model cache.
func devCache() string {
	if d := os.Getenv("SUSSURRANTE_WHISPER_CACHE_DIR"); d != "" {
		return d
	}
	return filepath.Join(os.Getenv("HOME"), ".cache", "sussurrante-whisper")
}

func fileSHA(path string) (string, error) {
	f, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer f.Close()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", err
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

type driver struct {
	args      args
	declared  []string
	modelPath func(string) (string, error)
	loaded    map[string]*whisper.Model
}

func skipLine(id, kind, reason string) string {
	b, _ := json.Marshal(map[string]string{"case": id, "package": pkg, "adapter": adapter, "skipped": kind, "reason": reason})
	return string(b)
}

func envelopeLine(id string, envelope []byte) string {
	idJSON, _ := json.Marshal(id)
	return fmt.Sprintf(`{"case":%s,"package":%q,"adapter":%q,"envelope":%s}`, idJSON, pkg, adapter, envelope)
}

func failure(code, message string) []byte {
	b, _ := json.Marshal(map[string]any{"ok": false, "error": map[string]string{"code": code, "message": message}})
	return b
}

// errorEnvelope is what the public API's error says on the wire: its category and message.
func errorEnvelope(err error) []byte {
	var e *whisper.Error
	if errors.As(err, &e) {
		return failure(string(e.Category), e.Message)
	}
	return failure("internal", err.Error())
}

func (d *driver) runCase(c testCase) (string, error) {
	for _, key := range sortedKeys(c.Run) {
		if key != "timeout_ms" && key != "external_decoder" {
			return "", fmt.Errorf("case '%s': run parameter '%s' is not implemented in the Go driver", c.ID, key)
		}
	}
	// The wire's `external_decoder`: a path, false (off) or absent (auto).
	ffmpeg := "auto"
	if raw, ok := c.Run["external_decoder"]; ok {
		var asPath string
		var asBool bool
		switch {
		case string(raw) == "null":
		case json.Unmarshal(raw, &asBool) == nil && !asBool:
			ffmpeg = "off"
		case json.Unmarshal(raw, &asPath) == nil && asPath != "":
			ffmpeg = "path:" + asPath
		default:
			// The typed API cannot say it: the wire's `invalid_options`.
			return envelopeLine(c.ID, failure("invalid_options", "external_decoder "+string(raw)+" is not a path, false or null")), nil
		}
	}
	for _, tag := range c.Requires {
		switch {
		case tag == "external_decoder":
			if !decoderAvailable(ffmpeg) {
				return skipLine(c.ID, "environment", "no external decoder (ffmpeg) is installed"), nil
			}
		case tag == "no_external_decoder":
			// True by construction, whatever is installed.
			if ffmpeg == "auto" {
				ffmpeg = "off"
			}
		case tag == "network:mirror":
			if d.args.mirror == "" {
				return skipLine(c.ID, "environment", "no fake mirror was given (--mirror)"), nil
			}
		case strings.HasPrefix(tag, "adapter:"):
			if strings.TrimPrefix(tag, "adapter:") != adapter {
				return skipLine(c.ID, "environment", tag+" is unmet in the Go module's ffi adapter"), nil
			}
		case strings.HasPrefix(tag, "surface:"):
			if !contains(d.declared, strings.TrimPrefix(tag, "surface:")) {
				return skipLine(c.ID, "not_applicable", "the Go module does not declare "+tag), nil
			}
		default:
			return "", fmt.Errorf("case '%s': unknown requirement '%s'", c.ID, tag)
		}
	}
	coreCase := contains(c.Requires, "surface:core_install")
	switch {
	case c.Op == "core_install":
		return d.coreInstall(c), nil
	case c.Op != "transcribe":
		return skipLine(c.ID, "environment", "the Go module has no model management yet (#63)"), nil
	}
	return d.transcribe(c, ffmpeg, coreCase)
}

func (d *driver) coreInstall(c testCase) string {
	w, err := whisper.New(whisper.WithCacheDir(filepath.Join(d.args.cacheRoots, c.ID)), whisper.WithMirror(d.args.mirror+"/case/"+c.ID))
	if err != nil {
		return envelopeLine(c.ID, errorEnvelope(err))
	}
	if err := w.Core().Install(context.Background(), nil); err != nil {
		return envelopeLine(c.ID, errorEnvelope(err))
	}
	return envelopeLine(c.ID, []byte(`{"ok":true,"result":null,"diag":null}`))
}

func (d *driver) transcribe(c testCase, ffmpeg string, coreCase bool) (string, error) {
	kind, _ := c.Input["kind"].(string)
	if kind != "file" && kind != "buffer" {
		return "", fmt.Errorf("case '%s': input kind '%s' is not implemented in the Go driver (samples is not declared)", c.ID, kind)
	}
	var audioPath string
	if name, ok := c.Input["fixture"].(string); ok {
		for _, p := range []string{filepath.Join(d.args.fixtures, name), filepath.Join(devCache(), "fixtures", name)} {
			if _, err := os.Stat(p); err == nil {
				audioPath = p
				break
			}
		}
		if audioPath == "" {
			return "", fmt.Errorf("fixture '%s' is neither committed nor fetched (cargo xtask core fetch)", name)
		}
	} else if p, ok := c.Input["path"].(string); ok {
		audioPath = p
	} else {
		return "", fmt.Errorf("case '%s' has no input", c.ID)
	}

	var modelID string
	if err := json.Unmarshal(c.Options["model"], &modelID); err != nil || modelID == "" {
		return "", fmt.Errorf("case '%s' has no model", c.ID)
	}
	// Per-call options, and the client settings that carry what a per-call zero cannot say.
	var opts whisper.Options
	var clientOpts []whisper.Option
	key := []string{modelID, ffmpeg}
	for _, name := range sortedKeys(c.Options) {
		raw := c.Options[name]
		rejected := func(why string) (string, error) {
			return envelopeLine(c.ID, failure("invalid_options", fmt.Sprintf("option '%s': %s", name, why))), nil
		}
		switch name {
		case "model":
		case "language":
			if json.Unmarshal(raw, &opts.Language) != nil {
				return rejected("not a string")
			}
		case "prompt":
			if json.Unmarshal(raw, &opts.Prompt) != nil {
				return rejected("not a string")
			}
		case "threads":
			var n int
			if json.Unmarshal(raw, &n) != nil {
				return rejected("not a count the module can take")
			}
			if n == 0 {
				// A per-call zero means the default, so a zero count is the client's to say.
				clientOpts = append(clientOpts, whisper.WithThreads(0))
				key = append(key, "threads=0")
			} else {
				opts.Threads = n
			}
		default:
			return rejected("the module has no such option")
		}
	}
	ctx := context.Background()
	if raw, ok := c.Run["timeout_ms"]; ok {
		var ms int64
		if json.Unmarshal(raw, &ms) != nil {
			return "", fmt.Errorf("case '%s': timeout_ms %s", c.ID, raw)
		}
		if ms <= 0 {
			// A zero Timeout is the client's (a context with no time left is a timeout, not invalid options).
			clientOpts = append(clientOpts, whisper.WithTimeout(time.Duration(ms)*time.Millisecond))
			key = append(key, fmt.Sprintf("timeout=%d", ms))
		} else {
			var cancel context.CancelFunc
			ctx, cancel = context.WithTimeout(ctx, time.Duration(ms)*time.Millisecond)
			defer cancel()
		}
	}
	switch {
	case ffmpeg == "off":
		clientOpts = append(clientOpts, whisper.WithoutFfmpeg())
	case strings.HasPrefix(ffmpeg, "path:"):
		clientOpts = append(clientOpts, whisper.WithFfmpegPath(strings.TrimPrefix(ffmpeg, "path:")))
	}

	var model *whisper.Model
	if coreCase {
		// The core comes only from where an install puts it: this case's own cache root, the mirror's
		// per-case URL, and no core directory.
		path, err := d.modelPath(modelID)
		if err != nil {
			return "", err
		}
		w, err := whisper.New(append(clientOpts, whisper.WithCacheDir(filepath.Join(d.args.cacheRoots, c.ID)), whisper.WithMirror(d.args.mirror+"/case/"+c.ID))...)
		if err != nil {
			return envelopeLine(c.ID, errorEnvelope(err)), nil
		}
		if model, err = w.Load(path); err != nil {
			return envelopeLine(c.ID, errorEnvelope(err)), nil
		}
		defer model.Close()
	} else {
		k := strings.Join(key, "|")
		var ok bool
		if model, ok = d.loaded[k]; !ok {
			path, err := d.modelPath(modelID)
			if err != nil {
				return "", err
			}
			w, err := whisper.New(append(clientOpts, whisper.WithCoreDir(d.args.coreDir))...)
			if err != nil {
				return envelopeLine(c.ID, errorEnvelope(err)), nil
			}
			if model, err = w.Load(path); err != nil {
				return "", fmt.Errorf("loading '%s': %v (cargo xtask core fetch)", modelID, err)
			}
			d.loaded[k] = model
		}
	}
	audio := whisper.File(audioPath)
	if kind == "buffer" {
		b, err := os.ReadFile(audioPath)
		if err != nil {
			return "", err
		}
		audio = whisper.Bytes(b)
	}
	t, err := model.Transcribe(ctx, audio, opts)
	if err != nil {
		return envelopeLine(c.ID, errorEnvelope(err)), nil
	}
	result, err := json.Marshal(t)
	if err != nil {
		return "", err
	}
	diag, err := json.Marshal(t.Diagnostics)
	if err != nil {
		return "", err
	}
	return envelopeLine(c.ID, []byte(fmt.Sprintf(`{"ok":true,"result":%s,"diag":%s}`, result, diag))), nil
}

// decoderAvailable: whether an external decoder could run: the case's own location, or ffmpeg on PATH.
func decoderAvailable(ffmpeg string) bool {
	executable := func(p string) bool {
		st, err := os.Stat(p)
		return err == nil && st.Mode().IsRegular() && st.Mode().Perm()&0o111 != 0
	}
	switch {
	case ffmpeg == "off":
		return false
	case strings.HasPrefix(ffmpeg, "path:"):
		return executable(strings.TrimPrefix(ffmpeg, "path:"))
	}
	for _, dir := range filepath.SplitList(os.Getenv("PATH")) {
		if dir != "" && executable(filepath.Join(dir, "ffmpeg")) {
			return true
		}
	}
	return false
}

func contains(list []string, s string) bool {
	for _, x := range list {
		if x == s {
			return true
		}
	}
	return false
}

func sortedKeys[V any](m map[string]V) []string {
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	return keys
}
