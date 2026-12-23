package laravelwhisper

import whisper "github.com/sussurrante/whisper-go"

// WithLoader swaps the language package's model loading for a function, so a test can answer from
// whispertest's fake and see what the provider handed down.
func WithLoader(load func(model string) (whisper.Transcriber, error)) Option {
	return func(p *Provider) { p.load = load }
}
