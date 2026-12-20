---
status: accepted (2026-12-19, ticket 12)
---

# Conformance is declarative cases, checked by one shared comparator against per-target goldens the Native core produces

Every language package goes through one Native core, and results are byte-identical within a target (tickets 08 and 13). So the conformance suite doesn't have to judge similarity across languages: it has to catch a package that marshals options, feeds audio, maps results, reports errors or manages models wrongly. The specification is RFC 2119 prose plus JSON Schemas plus declarative JSON conformance cases, all normative, with no code generation.

Each language package has a thin conformance driver. It runs the cases through the package's public API and writes the envelopes it gets as JSONL, without judging them. One comparator, a small Rust tool in the monorepo, judges every driver's output against goldens. The goldens are produced on each target by a core reference driver, a Rust driver over the core library crate linked against the release-candidate static archive, which exposes every optional surface (the CLI can't take an abort callback); they are stored per Native core version and target, and immutable once that core version is released. Comparison is exact on parsed JSON values (key order, string bytes, numbers as f64), so float formatting differences between languages never fail a case falsely. Tolerance classes (`same-words`, `wer:<x>`) are used only where bytes legitimately move: inputs through the external decoder, the drift report between core versions, and the sanity diff for a new target.

## Considered options

- **Port the comparison logic into each language's test suite:** no cross-language tool in PHP CI, but the pass/fail rules drift, which is exactly what the suite exists to prevent.
- **Generate per-language test code from the cases:** the cost of code generation for little gain over a data-driven driver.
- **Tolerance-based comparison across languages (08's table):** needed only for independent implementations. With a shared core it would hide real marshalling bugs.
- **Byte-compare the raw JSON a package re-serialises:** fails falsely on float formatting (`1e-5` vs `1.0e-5`) once results pass through PHP or Rust types.

## Consequences

- Every package's CI needs the Rust-built comparator, and the fake mirror used for model-management cases, built once per run and passed to the jobs.
- A core minor (output bytes change) can't be released without a drift report, judged by the tolerance classes and signed off by the maintainer. A core patch must reproduce the previous goldens byte for byte.
- Properties of how the core is built (language pre-detection = plain auto, OpenMP on = off, streamed = whole-buffer, test-loading every format and quantisation) are the Native core's own tests, not conformance cases.
- Spec 1.0 has three optional surfaces (the samples input, the abort hook and core install), declared in each package's conformance manifest; the core reference driver runs every one on every target. Engine cases therefore use 16 kHz mono WAV, so every package runs them, and samples cases are compared exactly against their WAV sibling. Rust declares no core install, because `build.rs` delivers the core.
- Error categories that can't be triggered for real (`core_crashed`, `platform_unsupported`, `cpu_unsupported`, `core_version_mismatch`, `adapter_unavailable`, `insufficient_disk_space`, plus `inference_failed` and `internal`, which have no real trigger either) are tested in each package's own suite. (`inference_failed` and `internal` added by ticket 30.) `spec/errors.json` marks each category as either conformance or package-tested.
- Option and field names at the API surface aren't checked by conformance, because drivers translate them. Each package's README maps its names to the wire names.

## Amendments

- (ticket 33) Until `cargo xtask core build` produces the release-candidate static archive (ADR 0006), the core reference driver links the core library crate from the workspace. The Native core code path is the same; the archive linkage returns with the release workflow. The comparator enforces "tolerance classes only where bytes legitimately move": a non-`exact` class is accepted only on a `like` case that requires `external_decoder`. The reference driver does not yet expose the samples input and the abort hook, because the library has no API for them; their cases are #35 and #36.
- (ticket 41) The fake mirror lives in the `conformance` crate (engine-free) and is built as the `mirror` binary; `cargo xtask mirror` runs the same code. It selects a case's faults through a `/case/<id>` path prefix on `HF_ENDPOINT` / `SUSSURRANTE_WHISPER_MIRROR`, so packages MUST accept a path in those base URLs (`spec/conformance.md#the-fake-mirror`). Cases of the model-management ops are added by #43 (and #42 for core install).
- (ticket 35) The core reference driver now exposes the samples surface, buffer inputs and the `external_decoder` run parameter, so samples cases (`like` their WAV sibling under `exact`) and external-decoder cases (`like` their sibling under `same-words`) run. The abort hook and `timeout_ms` are exposed by ticket 36. The environment tags are controlled by the driver: `no_external_decoder` runs with `external_decoder: false`, and `external_decoder` is an `environment` skip where no ffmpeg is installed.
- (ticket 43) The model-management cases (`spec/conformance/cases/models/`) all require `network:mirror`, so the core reference driver, which has no model management and no mirror, reports them as `environment` skips (it still rejects an op case that requires no tag). `case.schema.json` gained `env` (`HF_HUB_OFFLINE`, `HF_TOKEN`), `requests` (the mirror's log for the case: ranged resume versus restart, no request at all), `expect.includes` (a `list` result) and `cache_before.present` / `corrupt_present`. The cache layout and the requests are judged by the tooling, not the driver: `cargo xtask conformance php` starts the mirror in-process, prepares a cache root per case, and gives the comparator the evidence (`Evidence`, `--registry --cache-roots --mirror-log`). A transcription case in the PHP driver now goes through the SDK's own model ID resolution, from a cache the SDK filled with `models()->download()` through the mirror.
