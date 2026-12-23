package whisper_test

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	whisper "github.com/sussurrante/whisper-go"
)

func TestATranscriptSerialisesExactlyAsTheSpecificationsGolden(t *testing.T) {
	dirs, _ := filepath.Glob(filepath.Join("..", "spec", "conformance", "goldens", "*", "*"))
	if len(dirs) == 0 {
		t.Skip("no goldens next to the module")
	}
	n := 0
	for _, dir := range dirs {
		files, _ := filepath.Glob(filepath.Join(dir, "*.json"))
		for _, f := range files {
			if filepath.Base(f) == "MANIFEST.json" {
				continue
			}
			raw, _ := os.ReadFile(f)
			var tr whisper.Transcript
			if err := json.Unmarshal(raw, &tr); err != nil {
				t.Fatalf("%s: %v", f, err)
			}
			out, err := json.Marshal(tr)
			if err != nil {
				t.Fatal(err)
			}
			if string(out)+"\n" != string(raw) {
				t.Errorf("%s:\n got %s\nwant %s", f, out, raw)
			}
			n++
		}
	}
	if n == 0 {
		t.Fatal("no golden was read")
	}
}

func TestAnEmptyTranscriptHasEmptySegmentsAndNullLanguage(t *testing.T) {
	out, _ := json.Marshal(whisper.Transcript{})
	if string(out) != `{"text":"","language":null,"language_probability":null,"duration_ms":0,"segments":[]}` {
		t.Error(string(out))
	}
}

func TestEqualComparesTheSpecificationFieldsOnly(t *testing.T) {
	a := &whisper.Transcript{Text: "hi", Language: "en", Duration: time.Second, Segments: []whisper.Segment{{Start: 0, End: time.Second, Text: "hi"}}}
	b := *a
	b.Diagnostics.Threads = 7
	if !a.Equal(&b) {
		t.Error("Diagnostics are run-dependent and never compared")
	}
	b.Text = "ho"
	if a.Equal(&b) {
		t.Error("different text compared equal")
	}
}

func TestDiagnosticsHaveTheWireFormWithTheirExtraKeys(t *testing.T) {
	load := 12 * time.Millisecond
	d := whisper.Diagnostics{Adapter: "ffi", Target: "x", CoreVersion: "1.0.0", EngineCommit: "abc", Threads: 2, AvailableCores: 4,
		Load: &load, Decoder: "wav", Warnings: []whisper.Warning{{Code: "threads_exceed_available_cores", Message: "m"}},
		Extra: map[string]any{"x_wait_ms": 3}}
	out, err := json.Marshal(d)
	if err != nil {
		t.Fatal(err)
	}
	var back map[string]any
	json.Unmarshal(out, &back)
	for _, k := range []string{"adapter", "target", "core_version", "engine_commit", "threads", "available_cores", "load_ms", "decode_ms", "inference_ms", "core_ms", "decoder", "filtered_segments", "warnings", "x_wait_ms"} {
		if _, ok := back[k]; !ok {
			t.Errorf("no %s in %s", k, out)
		}
	}
	var d2 whisper.Diagnostics
	if err := json.Unmarshal(out, &d2); err != nil || d2.Load == nil || *d2.Load != load || d2.Extra["x_wait_ms"] != float64(3) || strings.Join([]string{d2.Warnings[0].Code}, "") != "threads_exceed_available_cores" {
		t.Errorf("%+v %v", d2, err)
	}
	d.Load = nil
	out, _ = json.Marshal(d)
	if !strings.Contains(string(out), `"load_ms":null`) {
		t.Errorf("a model that was already loaded says null: %s", out)
	}
}
