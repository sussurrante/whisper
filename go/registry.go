package whisper

import (
	_ "embed"
	"encoding/json"
	"sync"
)

// DefaultModelID is the Model ID used when none is given: the registry's own default.
const DefaultModelID = "base"

//go:embed resources/registry.json
var registryJSON []byte

// RegistryEntry is one model of the Model registry, read-only: Whisper transcription models and the
// Silero VAD models, told apart by Kind.
type RegistryEntry struct {
	// ID is the Model ID (`base`, `tiny.en`, `large-v3-turbo-q5_0`).
	ID string `json:"id"`
	// Kind is `transcription` or `vad`.
	Kind string `json:"kind"`
	// Family is `whisper` or `silero`.
	Family string `json:"family"`
	// Multilingual is nil for a VAD model.
	Multilingual *bool `json:"multilingual,omitempty"`
	// Size is the file's size in bytes.
	Size int64 `json:"size"`
	// SHA256 is the file's SHA-256, lowercase hex.
	SHA256 string `json:"sha256"`

	source registrySource
}

type registrySource struct {
	Repo     string `json:"repo"`
	Revision string `json:"revision"`
	File     string `json:"file"`
}

var (
	registryOnce    sync.Once
	registryEntries []RegistryEntry
)

func embeddedRegistry() []RegistryEntry {
	registryOnce.Do(func() {
		var doc struct {
			Models []struct {
				RegistryEntry
				Source registrySource `json:"source"`
			} `json:"models"`
		}
		if err := json.Unmarshal(registryJSON, &doc); err != nil {
			panic("the embedded registry is not valid: " + err.Error())
		}
		for _, m := range doc.Models {
			e := m.RegistryEntry
			e.source = m.Source
			registryEntries = append(registryEntries, e)
		}
	})
	return registryEntries
}

// Registry lists every model of the Model registry in the specification's order. The slice is a copy.
func Registry() []RegistryEntry {
	out := append([]RegistryEntry(nil), embeddedRegistry()...)
	for i := range out {
		if m := out[i].Multilingual; m != nil {
			v := *m
			out[i].Multilingual = &v
		}
	}
	return out
}

func findModel(id string) (RegistryEntry, bool) {
	for _, m := range embeddedRegistry() {
		if m.ID == id {
			return m, true
		}
	}
	return RegistryEntry{}, false
}
