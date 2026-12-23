package whisper

// AudioKind says which input an Audio is.
type AudioKind int

const (
	// AudioNone is the zero Audio: it fails with invalid_options.
	AudioNone AudioKind = iota
	// AudioFile is a file input: a path, recognised by content.
	AudioFile
	// AudioBytes is a buffer input: a whole file in memory, recognised by content.
	AudioBytes
	// AudioSamples is the samples input: already-decoded 16 kHz mono float samples (an optional
	// surface), taken as they are, with no detection, decoding or resampling.
	AudioSamples
)

// Audio is what a transcription is given. Make one with File, Bytes or Samples; the zero value is invalid.
type Audio struct {
	kind    AudioKind
	path    string
	data    []byte
	samples []float32
}

// File is a file input: the core recognises the format by content, never by extension.
func File(path string) Audio { return Audio{kind: AudioFile, path: path} }

// Bytes is a buffer input: a whole audio file held in memory. The slice is not copied; it is pinned
// for the duration of the call and must not be mutated meanwhile.
func Bytes(data []byte) Audio { return Audio{kind: AudioBytes, data: data} }

// Samples is a samples input: 16 kHz mono float samples, as the core takes them (a sample that is not a
// finite number is audio_corrupt). The slice is not copied; it is pinned for the duration of the call
// and must not be mutated meanwhile. An empty one is an empty Transcript.
func Samples(samples []float32) Audio { return Audio{kind: AudioSamples, samples: samples} }

// Kind says which input this is, so a fake can inspect a call.
func (a Audio) Kind() AudioKind { return a.kind }

// Path is the file input's path; "" for any other kind.
func (a Audio) Path() string { return a.path }

// Len is the buffer input's length in bytes, or the samples input's in samples; 0 for a file input.
func (a Audio) Len() int {
	if a.kind == AudioSamples {
		return len(a.samples)
	}
	return len(a.data)
}
