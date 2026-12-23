package whisper_test

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	whisper "github.com/sussurrante/whisper-go"
)

// These tests go through the public API with a scratch cache root each: nothing touches the default
// cache. The real silero file of the tooling's dev cache (`cargo xtask core fetch`) stands in where a
// file must hash to the registry's SHA-256; without it those tests skip.

const sileroID = "silero-v6.2.0"

type specEntry struct {
	ID           string `json:"id"`
	Kind         string `json:"kind"`
	Multilingual *bool  `json:"multilingual"`
	Size         int64  `json:"size"`
	SHA256       string `json:"sha256"`
}

func specRegistry(t *testing.T) (def string, models []specEntry) {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("..", "spec", "registry.json"))
	if err != nil {
		t.Skipf("spec/registry.json is not next to the module (split checkout): %v", err)
	}
	var doc struct {
		Default string      `json:"default"`
		Models  []specEntry `json:"models"`
	}
	if err := json.Unmarshal(raw, &doc); err != nil {
		t.Fatal(err)
	}
	return doc.Default, doc.Models
}

func specModel(t *testing.T, id string) specEntry {
	t.Helper()
	_, models := specRegistry(t)
	for _, m := range models {
		if m.ID == id {
			return m
		}
	}
	t.Fatalf("%s is not in the registry", id)
	return specEntry{}
}

func devCacheDir() string {
	if d := os.Getenv("SUSSURRANTE_WHISPER_CACHE_DIR"); d != "" {
		return d
	}
	return filepath.Join(os.Getenv("HOME"), ".cache", "sussurrante-whisper")
}

func realSilero(t *testing.T) []byte {
	t.Helper()
	b, err := os.ReadFile(filepath.Join(devCacheDir(), "models", "ggml-silero-v6.2.0.bin"))
	if err != nil {
		t.Skipf("the silero model is not in the dev cache (cargo xtask core fetch): %v", err)
	}
	return b
}

func newWhisper(t *testing.T, root string, opts ...whisper.Option) *whisper.Whisper {
	t.Helper()
	w, err := whisper.New(append([]whisper.Option{whisper.WithCacheDir(root)}, opts...)...)
	if err != nil {
		t.Fatal(err)
	}
	return w
}

// put writes <root>/models/<id>/<file>.
func put(t *testing.T, root, id, file string, content []byte) string {
	t.Helper()
	dir := filepath.Join(root, "models", id)
	if err := os.MkdirAll(dir, 0o777); err != nil {
		t.Fatal(err)
	}
	p := filepath.Join(dir, file)
	if err := os.WriteFile(p, content, 0o666); err != nil {
		t.Fatal(err)
	}
	return p
}

// sparse makes a file of size bytes, all zeros, without writing them.
func sparse(t *testing.T, root, id, file string, size int64) string {
	t.Helper()
	p := put(t, root, id, file, nil)
	if err := os.Truncate(p, size); err != nil {
		t.Fatal(err)
	}
	return p
}

func wantCategory(t *testing.T, err error, c whisper.Category) *whisper.Error {
	t.Helper()
	var e *whisper.Error
	if !errors.As(err, &e) || e.Category != c {
		t.Fatalf("want category %s, got %v", c, err)
	}
	return e
}

func TestTheEmbeddedRegistryIsTheSpecifications(t *testing.T) {
	def, models := specRegistry(t)
	got := whisper.Registry()
	if len(got) != len(models) {
		t.Fatalf("the module lists %d models, the specification %d", len(got), len(models))
	}
	for i, m := range models {
		g := got[i]
		if g.ID != m.ID || g.Kind != m.Kind || g.Size != m.Size || g.SHA256 != m.SHA256 {
			t.Errorf("entry %d: %+v, specification %+v", i, g, m)
		}
		if (g.Multilingual == nil) != (m.Multilingual == nil) {
			t.Errorf("%s: multilingual %v, specification %v", m.ID, g.Multilingual, m.Multilingual)
		}
	}
	if whisper.DefaultModelID != def {
		t.Errorf("DefaultModelID %q, specification %q", whisper.DefaultModelID, def)
	}
	got[0].ID = "tampered"
	if whisper.Registry()[0].ID == "tampered" {
		t.Error("Registry() hands out the module's own slice")
	}
}

func TestDefaultModelIsTheRegistrysUnlessSet(t *testing.T) {
	w := newWhisper(t, t.TempDir())
	if w.DefaultModel() != whisper.DefaultModelID {
		t.Errorf("default %q", w.DefaultModel())
	}
	w = newWhisper(t, t.TempDir(), whisper.WithDefaultModel("tiny"))
	if w.DefaultModel() != "tiny" {
		t.Errorf("default %q", w.DefaultModel())
	}
	_, err := w.LoadDefault()
	wantCategory(t, err, whisper.ModelMissing) // resolved first: tiny is not cached
}

func TestPathNamesTheCachedFileOnlyWhenItIsThere(t *testing.T) {
	root := t.TempDir()
	base := specModel(t, "base")
	models := newWhisper(t, root).Models()
	if got, err := models.CacheRoot(); err != nil || got != root {
		t.Fatalf("cache root %q, %v", got, err)
	}
	if _, ok := models.Path("base"); ok {
		t.Error("a missing model has a path")
	}
	if _, ok := models.Path("nope"); ok {
		t.Error("an unknown model has a path")
	}
	file := sparse(t, root, "base", base.SHA256+".bin", base.Size)
	if got, ok := models.Path("base"); !ok || got != file {
		t.Errorf("path %q %v, want %q", got, ok, file)
	}
	// A symlink is no cache entry.
	other := t.TempDir()
	link := filepath.Join(other, "models", "tiny")
	tiny := specModel(t, "tiny")
	real := sparse(t, other, "x", "real.bin", tiny.Size)
	if err := os.MkdirAll(filepath.Dir(link), 0o777); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(link, 0o777); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(real, filepath.Join(link, tiny.SHA256+".bin")); err != nil {
		t.Skip(err)
	}
	if _, ok := newWhisper(t, other).Models().Path("tiny"); ok {
		t.Error("a symlink counted as a cached model")
	}
}

func TestLoadingAnIDResolvesTheModelBeforeAnythingNative(t *testing.T) {
	root := t.TempDir()
	w := newWhisper(t, root)

	e := wantCategory(t, loadErr(w, "base"), whisper.ModelMissing)
	if !strings.Contains(e.Message, `Models().Download(ctx, "base"`) {
		t.Errorf("the message does not name the download: %s", e.Message)
	}
	wantCategory(t, loadErr(w, "nope"), whisper.UnknownModel)
	e = wantCategory(t, loadErr(w, sileroID), whisper.InvalidOptions)
	if !strings.Contains(e.Message, "vad") {
		t.Errorf("the message does not say what the model is: %s", e.Message)
	}
	wantCategory(t, loadErr(w, "base\x00"), whisper.InvalidOptions)

	base := specModel(t, "base")
	sparse(t, root, "base", base.SHA256+".bin", base.Size-1)
	wantCategory(t, loadErr(w, "base"), whisper.ModelCorrupt) // there, but not the registry's size
}

func loadErr(w *whisper.Whisper, ref string) error {
	m, err := w.Load(ref)
	if err == nil {
		m.Close()
	}
	return err
}

func TestListShowsEveryRegistryModelThenTheStaleFiles(t *testing.T) {
	root := t.TempDir()
	tiny := specModel(t, "tiny")
	sparse(t, root, "tiny", tiny.SHA256+".bin", tiny.Size)
	sparse(t, root, "tiny", tiny.SHA256+".bin.part", 10) // a download in progress is not stale
	put(t, root, "tiny", tiny.SHA256+".lock", nil)       // nor is its lock
	put(t, root, "tiny", "notes.txt", []byte("x"))       // not an entry name
	zeros := strings.Repeat("0", 64)
	stale := put(t, root, "tiny", zeros+".bin", []byte("old"))
	gone := put(t, root, "retired", zeros+".bin", []byte("older"))
	// Loose files in models/ (the tooling's flat dev cache) are not entries.
	if err := os.WriteFile(filepath.Join(root, "models", "ggml-base.bin"), []byte("flat"), 0o666); err != nil {
		t.Fatal(err)
	}

	list, err := newWhisper(t, root).Models().List()
	if err != nil {
		t.Fatal(err)
	}
	_, models := specRegistry(t)
	if len(list) != len(models)+2 {
		t.Fatalf("%d lines, want %d registry models and 2 stale: %+v", len(list), len(models), list)
	}
	for i, m := range models {
		want := whisper.StateMissing
		if m.ID == "tiny" {
			want = whisper.StatePresent
		}
		if list[i].ID != m.ID || list[i].State != want {
			t.Errorf("line %d: %+v, want %s %s", i, list[i], m.ID, want)
		}
	}
	paths := map[string]whisper.ModelStatus{}
	for _, l := range list[len(models):] {
		if l.State != whisper.StateStale {
			t.Errorf("%+v is not stale", l)
		}
		paths[l.Path] = l
	}
	if _, ok := paths[stale]; !ok {
		t.Errorf("%s is not listed as stale: %+v", stale, list[len(models):])
	}
	if s, ok := paths[gone]; !ok || s.ID != "retired" || s.Size != 5 {
		t.Errorf("%s: %+v", gone, s)
	}
}

func TestListOnACacheRootThatIsAFileIsCacheUnusable(t *testing.T) {
	f := filepath.Join(t.TempDir(), "file")
	os.WriteFile(f, []byte("x"), 0o666)
	_, err := newWhisper(t, f).Models().List()
	e := wantCategory(t, err, whisper.CacheUnusable)
	if !errors.Is(e, whisper.GroupModelManagement) {
		t.Error("cache_unusable is not in the model_management group")
	}
}

func TestVerifyChecksTheFileAndRemovesABadOne(t *testing.T) {
	root := t.TempDir()
	models := newWhisper(t, root).Models()
	ctx := context.Background()
	wantCategory(t, models.Verify(ctx, "nope"), whisper.UnknownModel)
	wantCategory(t, models.Verify(ctx, sileroID), whisper.ModelMissing)

	silero := specModel(t, sileroID)
	good := realSilero(t)
	file := put(t, root, sileroID, silero.SHA256+".bin", good)
	if err := models.Verify(ctx, sileroID); err != nil {
		t.Fatal(err)
	}
	flipped := append([]byte(nil), good...)
	flipped[0] ^= 0xff
	if err := os.WriteFile(file, flipped, 0o666); err != nil {
		t.Fatal(err)
	}
	wantCategory(t, models.Verify(ctx, sileroID), whisper.VerificationFailed)
	if _, err := os.Stat(file); !os.IsNotExist(err) {
		t.Error("the corrupt file was left under its verified name")
	}
}

func TestPruneRemovesStaleEntriesOnly(t *testing.T) {
	root := t.TempDir()
	tiny := specModel(t, "tiny")
	current := sparse(t, root, "tiny", tiny.SHA256+".bin", tiny.Size)
	part := put(t, root, "tiny", tiny.SHA256+".bin.part", []byte("part"))
	zeros := strings.Repeat("0", 64)
	put(t, root, "tiny", zeros+".bin", []byte("old"))
	put(t, root, "retired", zeros+".bin", []byte("older"))
	loose := filepath.Join(root, "models", "ggml-base.bin")
	os.WriteFile(loose, []byte("flat"), 0o666)

	removed, err := newWhisper(t, root).Models().Prune()
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"models/retired/" + zeros + ".bin", "models/tiny/" + zeros + ".bin"}
	if strings.Join(removed, ",") != strings.Join(want, ",") {
		t.Errorf("removed %v, want %v", removed, want)
	}
	for _, p := range []string{current, part, loose} {
		if _, err := os.Stat(p); err != nil {
			t.Errorf("prune removed %s", p)
		}
	}
	if _, err := os.Stat(filepath.Join(root, "models", "retired")); !os.IsNotExist(err) {
		t.Error("the emptied directory was left")
	}
}
