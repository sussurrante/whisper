# core/

The Native core: a Rust workspace over whisper.cpp behind a JSON C ABI ([ADR 0002](../docs/adr/0002-rust-native-core-json-abi.md), [ADR 0006](../docs/adr/0006-native-core-delivery.md)).

- Crates: `whisper-sys` (engine bindings), `whisper-core` (the library crate), `whisper-cdylib` (shared library), `whisper-cli` (process adapter), `xtask` (`cargo xtask`, the entry point for everyday tasks).
- A change to the Decoding profile, to output bytes or to an output path needs a core minor and a drift report ([ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md), [ADR 0010](../docs/adr/0010-beam5-decoding-profile-pinned-explicitly.md)). A core patch must reproduce the previous goldens byte for byte.
- Don't commit whisper.cpp sources, models, audio or builds. Any engine workaround gets a row in [`docs/upstream.md`](../docs/upstream.md).
- Audio input (#35): `whisper-core/src/audio/` decodes with Symphonia and resamples with rubato, streamed; the External decoder is a user-installed ffmpeg (CI installs it, local runs skip its tests without it). Compressed fixtures are encoded by `spec/conformance/fixtures/encode-fixtures.sh`.
- Conformance: `cargo xtask conformance core` runs the core reference driver (crate `reference-driver`) and judges its output with the comparator (crate `conformance`, engine-free) against `spec/conformance/goldens/<core-version>/<target>/`. `--bless` regenerates them; they are written only that way, never by hand. See `spec/conformance.md`.
- Before pushing: `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test` (from `core/`).

## Building and testing

- The engine source, the `base` model and the fixture WAV live in the cache (`~/.cache/sussurrante-whisper`, override with `SUSSURRANTE_WHISPER_CACHE_DIR`), never in the repo. `cargo xtask core fetch` puts them there, verified: the engine at the commit pinned in `whisper-sys/engine.pin` (the build refuses any other tree), the model by its `spec/registry.json` SHA-256. Run it before the first build; `--check` only verifies.
- Model-backed tests are `#[ignore]`d so a plain `cargo test` stays quick: run them with `cargo test -- --include-ignored` (CI does).
- `SUSSURRANTE_WHISPER_CHECK_ONLY=1` skips the engine build, for `cargo check` and `cargo clippy` only: a release build with it set panics, and the cdylib links with `--no-undefined`, so no other build with it set can produce a library.
- `whisper-sys/engine.pin` pins the commit and the SHA-256 of `include/whisper.h`; an engine bump updates both after reviewing the Decoding profile.
- The x86-64 ISA baseline is the explicit feature list in `whisper-sys/build.rs` (AVX, AVX2, FMA, F16C, BMI2), not `-march=x86-64-v3`.
- OpenMP is on (#37, ADR 0004): `whisper-sys/build.rs` builds LLVM's libomp with the host gcc from the release tarballs pinned in `whisper-sys/libomp.pin` (SHA-256 checked on every build; `cargo xtask core fetch` downloads them), and merges it with whisper.cpp and ggml into one static archive. `SUSSURRANTE_WHISPER_OPENMP=off` at build time builds without it (the ADR's per-target fallback, and the "off" side of the identity test). The core sets `KMP_BLOCKTIME=0` itself through `kmp_set_defaults`, once, before the first parallel region (`wsp_shim_openmp_init`); it never calls `setenv`.
- `cargo xtask core fetch --model <id>` also fetches other registry models (the KV-cache measurement uses it). `cargo run --release -p sussurrante-whisper-core --example openmp_blocktime|kv_cache` are the two measurements; CI runs them (`openmp-blocktime`, `kv-cache` jobs).
