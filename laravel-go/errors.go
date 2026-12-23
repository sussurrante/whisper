package laravelwhisper

import (
	"errors"
	"iter"

	whisper "github.com/sussurrante/whisper-go"
	"go.laravel.com/ai"
)

// ErrNoText is what the text-provider stubs return. Whisper only transcribes; the stubs exist because
// go.laravel.com registers a provider by name only as an ai.TextProvider.
var ErrNoText = errors.New("whisper: this provider transcribes audio and does not generate text; AI_PROVIDER must not name it")

// FailsOver says whether an error of this category is about this provider's environment or abilities
// (ADR 0009), so that another provider may succeed. Native core and model groups, audio_unsupported,
// timeout, core_crashed, inference_failed and internal fail over; the usage group, audio_unreadable,
// audio_corrupt, decoder_failed, aborted and the model-management group do not. A category added by
// a later specification minor is decided by its group.
func FailsOver(c whisper.Category) bool {
	switch c {
	case whisper.AudioUnsupported, whisper.Timeout, whisper.CoreCrashed, whisper.InferenceFailed, whisper.Internal:
		return true
	case whisper.Aborted:
		return false
	}
	switch c.Group() {
	case whisper.GroupNativeCore, whisper.GroupModel:
		return true
	}
	return false
}

// failover wraps err so that the framework's chain moves on to the next provider: the framework knows
// only its own error types (ProviderError with Retryable is the one a custom error can use), and the
// original stays reachable with errors.As and errors.Is.
func failover(err error, message string) error {
	var we *whisper.Error
	code := ""
	if errors.As(err, &we) {
		code = string(we.Category)
	}
	return &ai.ProviderError{Provider: Name, Code: code, Message: message, Retryable: true, Err: err}
}

// mapError turns an error of the language package into what the framework should see. caller is the
// context the framework passed in: when it has ended, the caller stopped the call (its own deadline
// or cancellation), nothing is wrapped and no other provider is tried.
func mapError(caller interface{ Err() error }, err error) error {
	if err == nil || caller.Err() != nil {
		return err
	}
	var we *whisper.Error
	if errors.As(err, &we) && FailsOver(we.Category) {
		return failover(err, we.Error())
	}
	return err
}

type textSeq = iter.Seq2[ai.StreamChunk, error]
