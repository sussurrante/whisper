// A package author's attempt to name the transcription provider trait. Expected: does not compile.
use laravel::ai::TranscriptionProvider; // not re-exported
use laravel::ai::provider::TranscriptionProvider as ViaModule; // `provider` is a private module (E0432: could not find it)
