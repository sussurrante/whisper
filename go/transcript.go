package whisper

import (
	"bytes"
	"encoding/json"
	"strings"
	"time"
)

// Segment is a contiguous span of the transcript with its text and start and end times, as Whisper
// emits it.
type Segment struct {
	Start, End time.Duration
	Text       string
}

// Warning is one of the Diagnostics' warnings (a code from the specification and a message).
type Warning struct {
	Code    string
	Message string
}

// Diagnostics are the run-dependent facts reported alongside a Transcript: timings, the effective
// thread count, the adapter and warnings. They are never part of the Transcript's JSON or equality.
type Diagnostics struct {
	Adapter        string
	Target         string
	CoreVersion    string
	EngineCommit   string
	Threads        int
	AvailableCores int
	// Load is the model's initialisation time; nil when the model was already loaded.
	Load             *time.Duration
	Decode           time.Duration
	Inference        time.Duration
	Core             time.Duration
	Decoder          string
	FilteredSegments int
	Warnings         []Warning
	// Extra holds the `x_` keys: extensions of this package or of the core (x_wait_ms: how long the
	// call waited for the model, in milliseconds).
	Extra map[string]any
}

// Transcript is the run-independent output of a successful transcription. Its JSON is exactly the
// specification's serialisation (duration_ms, start_ms, ...), without Diagnostics.
type Transcript struct {
	Text string
	// Language is the detected or forced language; "" when nothing was detected.
	Language string
	// LanguageProbability is the detected language's probability; 0 when the language was forced (the
	// wire says null).
	LanguageProbability float64
	Duration            time.Duration
	// Segments is never nil from this package: a Transcript of silence has none.
	Segments    []Segment
	Diagnostics Diagnostics

	// probabilityReported tells a probability of exactly 0 that the wire carried from a null.
	probabilityReported bool
}

func ms(d time.Duration) int64 { return int64(d / time.Millisecond) }

type wireSegment struct {
	StartMS int64  `json:"start_ms"`
	EndMS   int64  `json:"end_ms"`
	Text    string `json:"text"`
}

// MarshalJSON writes the specification's Transcript: the keys in its order, Segments as [] never null.
func (t Transcript) MarshalJSON() ([]byte, error) {
	var language, probability any
	if t.Language != "" {
		language = t.Language
	}
	if t.LanguageProbability != 0 || t.probabilityReported {
		probability = t.LanguageProbability
	}
	segments := make([]wireSegment, len(t.Segments))
	for i, s := range t.Segments {
		segments[i] = wireSegment{ms(s.Start), ms(s.End), s.Text}
	}
	return marshalOrdered(
		kv{"text", t.Text}, kv{"language", language}, kv{"language_probability", probability},
		kv{"duration_ms", ms(t.Duration)}, kv{"segments", segments},
	)
}

// UnmarshalJSON reads the specification's Transcript; Diagnostics are left as they were.
func (t *Transcript) UnmarshalJSON(b []byte) error {
	var w struct {
		Text                string        `json:"text"`
		Language            *string       `json:"language"`
		LanguageProbability *float64      `json:"language_probability"`
		DurationMS          int64         `json:"duration_ms"`
		Segments            []wireSegment `json:"segments"`
	}
	if err := json.Unmarshal(b, &w); err != nil {
		return err
	}
	t.Text, t.Language, t.LanguageProbability, t.probabilityReported = w.Text, "", 0, false
	if w.Language != nil {
		t.Language = *w.Language
	}
	if w.LanguageProbability != nil {
		t.LanguageProbability, t.probabilityReported = *w.LanguageProbability, true
	}
	t.Duration = time.Duration(w.DurationMS) * time.Millisecond
	t.Segments = make([]Segment, len(w.Segments))
	for i, s := range w.Segments {
		t.Segments[i] = Segment{time.Duration(s.StartMS) * time.Millisecond, time.Duration(s.EndMS) * time.Millisecond, s.Text}
	}
	return nil
}

// Equal compares the specification's fields only: Diagnostics are run-dependent.
func (t *Transcript) Equal(o *Transcript) bool {
	if t == nil || o == nil {
		return t == o
	}
	a, errA := t.MarshalJSON()
	b, errB := o.MarshalJSON()
	return errA == nil && errB == nil && bytes.Equal(a, b)
}

type kv struct {
	key   string
	value any
}

// marshalOrdered writes a JSON object with its keys in the given order.
func marshalOrdered(pairs ...kv) ([]byte, error) {
	var buf bytes.Buffer
	buf.WriteByte('{')
	for i, p := range pairs {
		if i > 0 {
			buf.WriteByte(',')
		}
		k, _ := json.Marshal(p.key)
		buf.Write(k)
		buf.WriteByte(':')
		v, err := json.Marshal(p.value)
		if err != nil {
			return nil, err
		}
		buf.Write(v)
	}
	buf.WriteByte('}')
	return buf.Bytes(), nil
}

// MarshalJSON writes the specification's Diagnostics (diagnostics.schema.json) with its x_ keys.
func (d Diagnostics) MarshalJSON() ([]byte, error) {
	var load any
	if d.Load != nil {
		load = ms(*d.Load)
	}
	warnings := make([]map[string]string, len(d.Warnings))
	for i, w := range d.Warnings {
		warnings[i] = map[string]string{"code": w.Code, "message": w.Message}
	}
	pairs := []kv{
		{"adapter", d.Adapter}, {"target", d.Target}, {"core_version", d.CoreVersion}, {"engine_commit", d.EngineCommit},
		{"threads", d.Threads}, {"available_cores", d.AvailableCores}, {"load_ms", load},
		{"decode_ms", ms(d.Decode)}, {"inference_ms", ms(d.Inference)}, {"core_ms", ms(d.Core)},
		{"decoder", d.Decoder}, {"filtered_segments", d.FilteredSegments}, {"warnings", warnings},
	}
	for _, k := range sortedExtra(d.Extra) {
		pairs = append(pairs, kv{k, d.Extra[k]})
	}
	return marshalOrdered(pairs...)
}

// UnmarshalJSON reads the specification's Diagnostics; keys it does not know other than x_ ones are dropped.
func (d *Diagnostics) UnmarshalJSON(b []byte) error {
	var raw map[string]json.RawMessage
	if err := json.Unmarshal(b, &raw); err != nil {
		return err
	}
	var w struct {
		Adapter          string                           `json:"adapter"`
		Target           string                           `json:"target"`
		CoreVersion      string                           `json:"core_version"`
		EngineCommit     string                           `json:"engine_commit"`
		Threads          int                              `json:"threads"`
		AvailableCores   int                              `json:"available_cores"`
		LoadMS           *int64                           `json:"load_ms"`
		DecodeMS         int64                            `json:"decode_ms"`
		InferenceMS      int64                            `json:"inference_ms"`
		CoreMS           int64                            `json:"core_ms"`
		Decoder          string                           `json:"decoder"`
		FilteredSegments int                              `json:"filtered_segments"`
		Warnings         []struct{ Code, Message string } `json:"warnings"`
	}
	if err := json.Unmarshal(b, &w); err != nil {
		return err
	}
	*d = Diagnostics{Adapter: w.Adapter, Target: w.Target, CoreVersion: w.CoreVersion, EngineCommit: w.EngineCommit,
		Threads: w.Threads, AvailableCores: w.AvailableCores,
		Decode: time.Duration(w.DecodeMS) * time.Millisecond, Inference: time.Duration(w.InferenceMS) * time.Millisecond,
		Core: time.Duration(w.CoreMS) * time.Millisecond, Decoder: w.Decoder, FilteredSegments: w.FilteredSegments}
	if w.LoadMS != nil {
		l := time.Duration(*w.LoadMS) * time.Millisecond
		d.Load = &l
	}
	for _, x := range w.Warnings {
		d.Warnings = append(d.Warnings, Warning{x.Code, x.Message})
	}
	for k, v := range raw {
		if strings.HasPrefix(k, "x_") {
			var value any
			if err := json.Unmarshal(v, &value); err == nil {
				if d.Extra == nil {
					d.Extra = map[string]any{}
				}
				d.Extra[k] = value
			}
		}
	}
	return nil
}

func sortedExtra(m map[string]any) []string {
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	for i := 1; i < len(keys); i++ {
		for j := i; j > 0 && keys[j] < keys[j-1]; j-- {
			keys[j], keys[j-1] = keys[j-1], keys[j]
		}
	}
	return keys
}
