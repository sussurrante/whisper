# Wire format (spec 1.0)

The key words MUST, MUST NOT, SHOULD and MAY are used as in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119). This document, the JSON Schemas in [`schemas/`](schemas/) and [`errors.json`](errors.json) are normative together; if they disagree, that is a spec bug fixed in a patch. Terms are those of [`CONTEXT.md`](../CONTEXT.md).

All JSON is UTF-8. Names are snake_case. Durations and timestamps are integer milliseconds.

## Transcription options and run parameters

[`options.schema.json`](schemas/options.schema.json) gives the **transcription options**: `model`, `language`, `prompt`, `threads`. [`run.schema.json`](schemas/run.schema.json) gives the **run parameters** that have a wire form: `timeout_ms` and `external_decoder`. The progress and abort hooks are not JSON and have no wire form.

- An absent key and `null` both mean the default. A package MUST NOT send a key it does not mean.
- `language` is an ISO 639-1 code; "auto" is `null`.
- `model` is a Model ID or a path (a Custom model).
- `external_decoder` is a path, `false` (off) or `null` (auto-detect).
- A package MAY use another unit for the timeout at its surface, but MUST convert it exactly to `timeout_ms`.

## Transcript

[`transcript.schema.json`](schemas/transcript.schema.json). Keys MUST appear in the order `text`, `language`, `language_probability`, `duration_ms`, `segments`; each segment's keys in the order `start_ms`, `end_ms`, `text`. The comparator checks key order; the schema cannot.

- Timestamps are the engine's centiseconds multiplied by 10, with no rounding rule.
- `duration_ms` is the number of decoded 16 kHz samples divided by 16, floored, after gapless trimming.
- A segment's `text` is the engine's bytes with leading and trailing whitespace trimmed. A segment whose text is empty after trimming MUST be dropped.
- The transcript `text` is the kept segments' untrimmed engine bytes concatenated, then trimmed. UTF-8 is decoded from the concatenated bytes (which repairs a character split across a segment boundary); each segment is decoded on its own. Invalid sequences become U+FFFD. No Unicode normalisation is applied.
- **Annotation-only segments are dropped** ([ADR 0007](../docs/adr/0007-output-semantics-language-predetection-annotation-filter.md)). A segment whose whole trimmed text is one `[…]` or `(…)` annotation, or consists only of `♪` or `♫`, MUST NOT appear in `segments` or in `text`. An annotation inside speech is kept. Each dropped segment adds one to Diagnostics `filtered_segments`. Silence therefore gives an empty transcript with `language` and `duration_ms` set.
- `language` and `language_probability`:
  - a multilingual model and no language given: the detected language and its probability;
  - a forced language: that language and `null`;
  - a `.en` model, registry or custom: `en` and `null`; auto-detection is never run;
  - zero-length audio: `null` and `null`, with no engine call. This rule wins over the two above, but option validation runs first, so `.en` with a forced non-English language is `invalid_options` even on empty audio.
- Invariants (checked on every successful result): `0 <= start_ms <= end_ms <= duration_ms`; segments are ordered by `start_ms`. Contiguity and non-overlap are not promised. Audio shorter than 100 ms yields no segments.

## Diagnostics

[`diagnostics.schema.json`](schemas/diagnostics.schema.json). The keys are fixed and the values are never compared by the Conformance suite. A package MAY add keys with an `x_` prefix; new standard keys arrive in spec minors.

Timings, all in milliseconds:

- `load_ms`: model initialisation only; `null` when the model was already loaded.
- `decode_ms`: sniffing, decoding and resampling, including the External decoder when it runs.
- `inference_ms`: everything the engine does, including language pre-detection.
- `core_ms`: the Native core's wall time from receiving the call to returning the envelope (under the process adapter, from the CLI's `main` to the envelope write).

Package overhead is the host's wall time minus `core_ms`. `warnings` is a list of `{code, message}`; spec 1.0 defines the codes `threads_exceed_available_cores` and `multiple_loaded_models`.

## Envelope

[`envelope.schema.json`](schemas/envelope.schema.json) ([ADR 0002](../docs/adr/0002-rust-native-core-json-abi.md)). A success is `{"ok": true, "result": <Transcript>, "diag": <Diagnostics>}`; a failure is `{"ok": false, "error": {"code": <error category>, "message": <text>}}`. The Transcript and Diagnostics are siblings: Diagnostics are never inside the Transcript. For operations that produce no Transcript (`download`, `list`, `verify`, `prune`, `core_install`) a success has `result` and `diag` set to `null`.

## Error categories

[`errors.json`](errors.json), validated by [`schemas/errors.schema.json`](schemas/errors.schema.json), lists the 26 **error categories** in six groups: usage, audio, model, model management, Native core and run outcome. A package MUST report exactly these codes; the category is the contract and the message never is. Each category is marked `conformance` (asserted by the shared suite) or `package-tested` (cannot be triggered for real without test hooks, so each package tests it with fakes).
