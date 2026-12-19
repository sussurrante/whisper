# core/

The Native core: a Rust workspace over whisper.cpp behind a JSON C ABI ([ADR 0002](../docs/adr/0002-rust-native-core-json-abi.md), [ADR 0006](../docs/adr/0006-native-core-delivery.md)).

- Crates: `whisper-sys` (engine bindings), `whisper-core` (the library crate), `whisper-cdylib` (shared library), `whisper-cli` (process adapter), `xtask` (`cargo xtask`, the entry point for everyday tasks).
- A change to the Decoding profile, to output bytes or to an output path needs a core minor and a drift report ([ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md), [ADR 0010](../docs/adr/0010-beam5-decoding-profile-pinned-explicitly.md)). A core patch must reproduce the previous goldens byte for byte.
- Don't commit whisper.cpp sources, models, audio or builds. Any engine workaround gets a row in [`docs/upstream-gaps.md`](../docs/upstream-gaps.md).
- Before pushing: `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test` (from `core/`).
