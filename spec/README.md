# spec/

The Specification: prose, JSON Schemas, `registry.json`, conformance cases, fixtures and goldens ([ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md)). **1.0, frozen**: a fix to the prose, schemas or cases is a patch; new cases, options and Diagnostics keys are a minor; changing or removing one is a major.

- [`wire-format.md`](wire-format.md): options, Transcript, Diagnostics, envelope and error categories.
- [`conformance.md`](conformance.md): case, manifest and driver output formats.
- [`errors.json`](errors.json): the 26 error categories.
- [`schemas/`](schemas/): the JSON Schemas. Each has hand-written examples under `schemas/examples/<name>/{valid,invalid}/`; `cargo xtask spec check` verifies that every schema accepts its valid examples and rejects its invalid ones, and validates `spec/<name>.json` against `schemas/<name>.schema.json` when both exist.

## Model registry

- [`registry.json`](registry.json): the source of truth. The 33 official whisper.cpp `.bin` models (`ggerganov/whisper.cpp`, quantised and `.en` included) and the two Silero VAD models (`ggml-org/whisper-vad`), each pinned to a Hugging Face commit, with size and SHA-256.
- [`schemas/registry.schema.json`](schemas/registry.schema.json): its JSON Schema. It has no `aliases`, and a model ID can't contain `/` (a reference with `/` is a custom model path).
- [`registry-generate.sh`](registry-generate.sh): the only way `registry.json` changes. It reads size and SHA-256 from the Hugging Face tree API (`lfs.size`, `lfs.oid`) at the pinned commits, never from upstream's SHA-1 list. Changing a pinned revision is a spec minor.
- Copies embedded in packages are generated with `cargo xtask registry sync` and checked in CI by `cargo xtask registry check`, which fails on any `registry.json` outside `spec/` that differs.
- Licences: each entry's `licence` is read by the generator from the `license` field of the pinned repo's Hugging Face card (MIT for both `ggerganov/whisper.cpp` and `ggml-org/whisper-vad`). The card of `openai/whisper-large-v3` says Apache-2.0, but that is a different repo; the files we pin are the ggml conversions hosted in `ggerganov/whisper.cpp`.
- Some constraints are enforced by `core/xtask/tests/registry.rs`, not by the schema: `default` names a transcription model, IDs are unique, and `source.file` is `ggml-<id>.bin`.
