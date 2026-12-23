# Polyglot Whisper SDK

An open-source SDK for local Whisper speech-to-text in PHP, Rust and Go, held to one shared behavioural specification, plus a transcription provider for each Laravel AI SDK (`laravel/ai`, `laravel-rust`, `go.laravel.com/ai`; the framework's own AI package).

## Language

**Whisper SDK**:
The framework-agnostic library in one target language that performs local Whisper transcription.
_Avoid_: binding, wrapper, client

**Language package**:
The Whisper SDK as published for one language: the Composer package, Cargo crate or Go module. In Rust it is the one public crate; the crates that build the Native core belong to the Native core, not to the language package.
_Avoid_: port, implementation (when meaning the published artefact)

**Laravel provider**:
The thin layer that registers a Whisper SDK as a transcription provider in a Laravel AI SDK; one per framework, named by it: the **Laravel PHP provider** (`laravel/ai`), the **Laravel Rust provider** (`laravel-rust`'s `ai` feature) and the **Laravel Go provider** (`go.laravel.com/ai`). It is never part of a language package, which stays framework-agnostic.
_Avoid_: driver, integration, port, gateway (gateway is a `laravel/ai` term for one part of a provider)

**Specification**:
The language-independent statement of required behaviour that every language package must satisfy.
_Avoid_: contract, standard, API definition

**Conformance suite**:
The shared set of conformance cases, fixtures and goldens that checks whether a language package satisfies the specification; covers only what a language package can get wrong, not properties of how the Native core is built, which the Native core's own tests check.
_Avoid_: parity tests, compliance tests

**Conformance case**:
One declarative check in the conformance suite: an input, pinned transcription options, and one expected outcome (the golden, an error category, or likeness to another case under a tolerance class).
_Avoid_: test, fixture (the audio a case uses), scenario

**Golden**:
The expected Transcript for one conformance case, produced through the Native core for one Native core version and one target, and immutable once that core version is released.
_Avoid_: snapshot, expected output, baseline

**Conformance driver**:
The thin per-language program that runs conformance cases through a language package's public API and reports each outcome; it never judges pass or fail.
_Avoid_: runner, harness, test adapter (adapter is taken)

**Optional surface**:
A part of the specification a language package may leave out of its public API, declared in its conformance manifest; spec 1.0 has three: the samples input, the abort hook and core install.
_Avoid_: optional feature, capability, extension

**Tolerance class**:
A named rule for comparing two Transcripts that may legitimately differ, such as across Native core versions or through the external decoder; within one target and core version, comparison is always exact.
_Avoid_: fuzzy match, threshold (alone), similarity

**Drift report**:
The comparison, judged by tolerance classes and signed off by the maintainer, between a new Native core version's Transcripts and the previous one's, required for any core release that changes output bytes.
_Avoid_: regression report, diff, golden update

**Engine**:
whisper.cpp, the native inference library that runs Whisper models. Only one engine is supported.
_Avoid_: backend (reserved for compute backends such as CPU or Metal), runtime

**Upstream gap**:
A shortcoming in a project we depend on (the engine, `laravel/ai`, `laravel-rust`, `go.laravel.com/ai`) that we report upstream and, until it is fixed there, work around on our side; each one is listed in the upstream gap register with its workaround and the condition for removing it.
_Avoid_: upstream bug (alone), patch, hack

**Native core**:
The project-owned native library, built from the pinned engine plus audio decoding and shipped prebuilt per platform, that every language package loads, directly or through its CLI executable.
_Avoid_: shim, binding, libwhisper, native artefact

**Adapter**:
The way a language package reaches the Native core: the **FFI adapter** loads it in-process, the **process adapter** runs its CLI executable once per transcription, and the **library adapter** compiles it into the host program (Rust, and the core reference driver).
_Avoid_: runtime, driver, transport

**Native core install**:
The verified Native core for one version and target, unpacked under the cache root by an explicit install step; present only once verified, never fetched during a transcription.
_Avoid_: binary, runtime, vendor lib

**Pin file**:
The generated `core-pin.json` a language package embeds: one Native core version and, per target, the SHA-256 of the shared archive and of the files inside it that the package re-hashes before every load or exec. A release artefact, never written by hand; a dry run's is refused.
_Avoid_: lockfile, manifest (a conformance manifest is something else), checksum file

**Target**:
One platform the Native core is built for, fixed by operating system, CPU architecture and ISA baseline; results are byte-identical within a target for one Native core version and one libm (the host's C library), and may differ across targets and across libms.
_Avoid_: platform (when meaning a build), CPU variant, architecture (alone)

**ISA baseline**:
The minimum CPU instruction set a target is compiled for (x86-64-v3, `armv8.2-a+dotprod+fp16`); a CPU below it can't run that target.
_Avoid_: CPU level, march, microarchitecture

**Support tier**:
How far the project stands behind an environment in the support matrix: **supported** (built and checked by CI on every release), **unverified** (built and expected to work, not checked by CI) or **unsupported** (not built, or known not to work).
_Avoid_: compatibility level, official/unofficial, best effort (reserved for the Timeout under the FFI and library adapters, where only the process adapter's kill is a hard limit)

**Support matrix**:
The one published table of environments (targets, language and framework versions, SAPIs and hosts) with the support tier of each; the single statement of what the project stands behind.
_Avoid_: compatibility table, requirements, platform list

**Loaded model**:
A model held in memory for reuse across transcriptions, running one transcription at a time.
_Avoid_: context, session, warm model

**Available cores**:
The CPU cores a process may actually use, after its affinity mask and container CPU quota; the ceiling for the automatic thread count.
_Avoid_: CPU count, hardware concurrency, cores (alone)

**Timeout**:
The caller's limit on a transcription's wall-clock time, covering the whole call; when it expires the transcription ends with a timeout outcome.
_Avoid_: deadline, time limit

**Abort**:
The host cancelling a transcription in progress for its own reasons; distinct from a timeout.
_Avoid_: cancel (as the outcome), interrupt, kill

**Model registry**:
The specification's fixed list of known models (Whisper transcription models and the Silero VAD models, told apart by `kind`; `family` is `whisper` or `silero`) with their model IDs, download sources and checksums; shipped inside each language package, never extended by users.
_Avoid_: catalogue, model list

**Model ID**:
The registry's name for one model file, taken from upstream's file name without decoration (`base`, `tiny.en`, `large-v3-turbo-q5_0`); no aliases.
_Avoid_: model name, alias, slug

**Custom model**:
A model given by file path instead of a model ID; outside the model registry and the model cache, and never downloaded or verified by the SDK.
_Avoid_: local model, user model, unregistered model

**Fake mirror**:
The local HTTP server of the conformance tooling that stands in for Hugging Face and GitHub Releases, serving the model registry's files and core release assets, with deterministic per-case faults and a request log, so model management and core install are tested for real; packages reach it only through their ordinary `HF_ENDPOINT` and `SUSSURRANTE_WHISPER_MIRROR` settings.
_Avoid_: mock server, test server, stub registry

**Model cache**:
The on-disk location, laid out as the specification defines and shared by all language packages, where downloaded models are stored; re-downloadable, and a model is present in it only once verified. Its root is `SUSSURRANTE_WHISPER_CACHE` (or a package's `cacheRoot`); the build tooling's separate flat cache of fetched dev files (`models/ggml-*.bin`, the engine, fixtures) is `SUSSURRANTE_WHISPER_CACHE_DIR` and is not a model cache.
_Avoid_: model store, model directory

**Stale entry**:
A file in the model cache that the model registry no longer vouches for: one under a SHA-256 or an ID the registry doesn't list, or a current file of the wrong size. Never deleted automatically; the list operation shows it and the prune operation removes it.
_Avoid_: orphan, outdated file, garbage

**Built-in formats**:
The audio file formats every language package recognises by content and decodes with no external tool: WAV (PCM), MP3, FLAC and OGG/Vorbis.
_Avoid_: floor, native formats, supported formats

**Audio input**:
What a transcription is given: a **file input** (a path), a **buffer input** (bytes in memory), both recognised by content, or a samples input.
_Avoid_: audio source (a `laravel/ai` term for storage, URL and base64), audio file (when a buffer is meant)

**Samples input**:
Audio input handed to the Native core as already-decoded 16 kHz mono float samples, bypassing format detection and decoding.
_Avoid_: raw PCM, raw audio

**External decoder**:
A user-installed ffmpeg that the SDK invokes, never links, to decode audio outside the built-in formats; optional and auto-detected.
_Avoid_: ffmpeg path, ffmpeg fallback, transcoder

**Segment**:
A contiguous span of the transcript with its text and start and end times, as Whisper emits it; a transcript always carries its list of segments, which is empty when nothing was said.
_Avoid_: chunk, utterance, cue

**Non-speech annotation**:
A bracketed note the model writes instead of speech, such as `[BLANK_AUDIO]` or `(music)`; a segment made only of one is dropped from the transcript, while one inside speech is kept.
_Avoid_: tag, sound event, noise marker

**Detected language**:
The language Whisper identifies in the audio when the caller doesn't set one, reported with its probability.
_Avoid_: auto language, spoken language

**Transcription options**:
The caller's choices that can change a transcript: the model, the language, the prompt and the thread count.
_Avoid_: decoding options, parameters, settings

**Run parameters**:
Per-call settings that never change a successful transcript: the timeout, the external decoder's location, and the progress and abort hooks.
_Avoid_: options (when meaning these), run options

**Decoding profile**:
The fixed engine decoding settings the Native core applies to every transcription, such as the search strategy and the temperature fallback: every engine setting except those the transcription options fill; defined per Native core version and never set by the caller.
_Avoid_: decode params, decoding options, presets, whisper params

**Transcript**:
The run-independent output of a successful transcription: the text, the language, its probability, the audio duration and the segments; compared by the conformance suite.
_Avoid_: result, response (a `laravel/ai` term), output

**Diagnostics**:
The run-dependent facts reported alongside a transcript, such as timings, the effective thread count, the adapter and warnings; never compared by the conformance suite.
_Avoid_: diag (outside the wire format), metadata, stats

**Package overhead**:
The time a language package and its adapter add to a transcription: the caller's wall time minus the time the Native core reports for itself in Diagnostics.
_Avoid_: language overhead (reads as the cost of detecting the language), binding overhead, wrapper cost

**First transcription**:
A transcription that has to load its model first, so its time includes the load; contrasted with a transcription on a Loaded model.
_Avoid_: cold start, cold run, warm/cold (alone)

**Error category**:
The specification's stable name for one kind of failure, the same in every language package, belonging to one of six groups: usage, audio, model, model management, Native core, and run outcome.
_Avoid_: error code (alone), error type, exception (a language-level expression of it)
