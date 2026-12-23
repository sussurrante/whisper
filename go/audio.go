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
)

// Audio is what a transcription is given. Make one with File or Bytes; the zero value is invalid.
// The samples input (16 kHz mono float32) is an optional surface this package does not expose yet.
type Audio struct {
	kind AudioKind
	path string
	data []byte
}

// File is a file input: the core recognises the format by content, never by extension.
func File(path string) Audio { return Audio{kind: AudioFile, path: path} }

// Bytes is a buffer input: a whole audio file held in memory. The slice is not copied; it is pinned
// for the duration of the call and must not be mutated meanwhile.
func Bytes(data []byte) Audio { return Audio{kind: AudioBytes, data: data} }

// Kind says which input this is, so a fake can inspect a call.
func (a Audio) Kind() AudioKind { return a.kind }

// Path is the file input's path; "" for any other kind.
func (a Audio) Path() string { return a.path }

// Len is the buffer input's length in bytes; 0 for any other kind.
func (a Audio) Len() int { return len(a.data) }
