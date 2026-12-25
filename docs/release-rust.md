# Releasing the Rust crate

The Rust language package does not block v1 ([ADR 0012](adr/0012-rust-go-and-laravel-rust-go-providers.md)). `cargo xtask release readiness` checks it apart, under the ids `rust-crate-*`, and prints its own verdict line; a pending item here never holds back the v1 verdict. Nothing below is done by an agent: no tag, no `cargo publish`, no claiming of names (hard rule 6).

**Published 2026-12-25** at the maintainer's instruction: `sussurrante-whisper-sys` and `sussurrante-whisper-core` 1.0.0, `sussurrante-whisper` 0.1.0. The sections below on what was left record the state before that; the next versions need the Trusted Publishing setup of [`release-packages.md`](release-packages.md).

## What is ready

- **The crate** ([`rust/`](../rust/AGENTS.md)): all of specification 1.0 that a Rust package declares (file, buffer and samples input, the abort hook, models, errors, the `Transcriber` seam and its fake; the core install is not declared, [ADR 0006](adr/0006-native-core-delivery.md)). Conformance runs through its public API in CI on Linux x86-64, Linux arm64 and macOS arm64 (the macOS arm64 leg is configured but has not run yet: [support matrix](support-matrix.md)), and again for the crate linked by GCC 8 in `almalinux:8` on both Linux architectures.
- **Metadata:** description, repository, readme, keywords, categories and `rust-version` (the MSRV, 1.89, has its own CI leg) on `sussurrante-whisper`; the sys and core crates declare the combined licence expression of [#27](https://github.com/sussurrante/whisper/issues/27) Q7, `MIT AND MPL-2.0 AND Apache-2.0 WITH LLVM-exception AND GPL-3.0-or-later WITH GCC-exception-3.1`, and `deny.toml` allows its GCC part for those two crates only. The public crate's own code is MIT.
- **No SIGILL before `main`:** a program that links the crate, built with GCC 8 against the shipped object, is run under QEMU with a CPU model below the baseline (`.github/scripts/rust-cpu-probe.sh`): it starts, and `load()` answers `cpu_unsupported`. The script holds the two controls that make that evidence (the same program under a full CPU reaches the model file; a baseline instruction dies under the below-baseline CPU). macOS arm64 has no such CPU: every Apple Silicon Mac meets the baseline.

## The crates.io names to claim

Free on crates.io when checked on 2026-12-23 (a name can be taken at any time; claim them together):

- `sussurrante-whisper-sys`
- `sussurrante-whisper-core`
- `sussurrante-whisper`

The sys and core crates are the Native core's Rust side, published at the core version with an internal API; `sussurrante-whisper` is the language package, on its own semver, pinned `=` to one core version ([#25](https://github.com/sussurrante/whisper/issues/25) Q1). Whether they also need a repository, and Trusted Publishing for them, are in [`release-packages.md`](release-packages.md) ([#69](https://github.com/sussurrante/whisper/issues/69)): the crates are published from this repository, with no split, and the first publish of each crate cannot use Trusted Publishing. The crates.io names were checked again on 2026-12-24 (all three still free).

## What is left, and who does it

1. **Pin the released core in the sys crate.** The download of [ADR 0006](adr/0006-native-core-delivery.md) is built (`core/whisper-sys/build.rs` and `fetch_core.rs`, [#70](https://github.com/sussurrante/whisper/issues/70)): outside this repository the build script downloads the target's static archive of the core release, checks its pinned SHA-256 and links it; it downloads nothing on docs.rs, or with `CARGO_NET_OFFLINE`, and honours `SUSSURRANTE_WHISPER_LIB_PATH` and `SUSSURRANTE_WHISPER_MIRROR`. CI builds the packaged crate that way from a never-published release (`.github/scripts/rust-crate-consumer.sh`). What is missing is the pin: after `core-v1.0.0`, copy the release's `core-pin.json`, untouched, to `core/whisper-sys/core-pin.json` (the same file as [`release-v1.md`](release-v1.md) step 8). `rust-crate-delivery` stays pending until it is there.
2. **After `core-v1.0.0`:** the maintainer sets the versions (the sys and core crates at the core version, the language package at its own, its `=` pin to the core), removes `publish = false` from the three crates (`rust-crate-publish`: the language package's own line and the workspace's, which the sys and core crates inherit), and publishes in this order: `sussurrante-whisper-sys`, `sussurrante-whisper-core`, `sussurrante-whisper`. `cargo package` of each is the dry run.
3. **The names:** the maintainer claims them (`rust-crate-names` cannot see it, so it stays pending). Claiming is the first `cargo publish` of each crate, so it waits for step 1 or publishes a crate nobody can build ([`release-packages.md`](release-packages.md)).
