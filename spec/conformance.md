# Conformance formats (spec 1.0)

RFC 2119 key words apply. The schemas in [`schemas/`](schemas/) are normative; this file explains them. Background: [ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md).

## Conformance case

[`case.schema.json`](schemas/case.schema.json). One file per case at `spec/conformance/cases/<group>/<id>.json`; the groups are `engine`, `decoding`, `output`, `errors`, `models` and `core-install`. A case is declarative data and holds an input, pinned transcription options and exactly one expected outcome:

- `{"golden": true}`: the Transcript equals the Golden for the target and Native core version;
- `{"error": "<category>"}`: the envelope is a failure with that category (the message is never asserted);
- `{"like": "<case id>", "class": "<tolerance class>"}`: the Transcript is like that case's Transcript under the class.

For a transcribe case (the default `op`) the model is always a registry ID, `threads` is always pinned and `expect` is required. When `expect` is an error, `options` and `run` are only required to be objects, so a case can pass `threads: 0`, `language: "english"` or `timeout_ms: 0` and expect `invalid_options`; for a golden or `like` outcome they are validated strictly. A case with `input.kind: samples` MUST list `surface:samples` in `requires`.

`requires` holds environment tags (`external_decoder`, `no_external_decoder`, `adapter:process`, `adapter:ffi`, `network:mirror`) and optional surfaces (`surface:samples`, `surface:abort`, `surface:core_install`). A case whose environment tag is unmet is a reported skip; one whose surface the package doesn't declare is "not applicable", which is a different outcome.

## Model management and core install

A case with another `op` (`download`, `list`, `verify`, `prune`, `core_install`) asserts an error category (`expect.error`), an explicit `{"ok": true}`, or the cache layout, never a golden or a `like`. `download` and `verify` need `options.model`. `mirror` sets faults on the fake mirror and `cache_before` prepares the cache.

`cache_after` is a map from a path relative to the cache root to the file's size in bytes, or `null` when the file must be absent. The paths are provisional until model management ([#43](https://github.com/sussurrante/whisper/issues/43)) fixes the cache layout.

## Tolerance classes

`exact` (parsed JSON values equal), `same-words`, and `wer:<x>`; the comparator implements them ([#12](https://github.com/sussurrante/whisper/issues/12) Q12). Within one target and Native core version comparison is exact; the other classes apply only to external-decoder inputs, drift reports and a new target's sanity diff.

## Conformance manifest

[`manifest.schema.json`](schemas/manifest.schema.json). A package declares its name, the spec version it implements, the adapters it has, and which of the three **optional surfaces** it exposes: `samples`, `abort`, `core_install`. Everything else is mandatory.

## Driver output

[`driver-output.schema.json`](schemas/driver-output.schema.json). A **conformance driver** writes one JSON object per line (JSONL) per case: `{"case", "package", "adapter", "envelope"}`, where `envelope` is the [envelope](wire-format.md#envelope) it got from the package's public API. It never judges the outcome. `package` is `core` for the core reference driver, which has no conformance manifest: it exposes every optional surface and runs every case.

A driver also reports the cases it didn't run, as `{"case", "package", "adapter", "skipped": "environment" | "not_applicable", "reason"}` with no envelope: `environment` for an unmet environment tag, `not_applicable` for an optional surface the package doesn't declare. The two are different outcomes ([#12](https://github.com/sussurrante/whisper/issues/12) Q5, Q7).
