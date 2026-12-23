package spike

import (
	"errors"
	"iter"

	"go.laravel.com/ai"
)

type iter2 = iter.Seq2[ai.StreamChunk, error]

// ErrNoText is what the TextProvider stubs return.
var ErrNoText = errors.New("whisper: this provider does not generate text")
