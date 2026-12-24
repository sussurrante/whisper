# sussurrante/whisper

Local Whisper speech-to-text for PHP, Rust and Go, held to one shared behavioural specification, plus a transcription provider for each Laravel AI SDK (`laravel/ai`, `laravel-rust`, `go.laravel.com/ai`). No separate service to operate. v1 builds the PHP SDK and the Laravel PHP provider; the Rust crate, the Go module and the Laravel Rust and Laravel Go providers follow, started in parallel and never blocking v1 ([ADR 0012](docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)).

**Status: the v1 build is nearly complete; nothing is released.** The Native core builds on Linux x86-64, Linux arm64 and macOS arm64, the PHP SDK and the Laravel PHP provider are built, and the Rust crate and the Go module are placeholders; the Laravel Rust and Laravel Go providers are planned. There is no release yet: core 0.0.0 is unreleased, so there is no published Native core to install, the package names are provisional and nothing is on Packagist or crates.io. The figures of the published benchmark run (Package overhead, real-time factor, throughput) are pending: see [`bench/README.md`](bench/README.md). The build runs from the [tracking issue #28](https://github.com/sussurrante/whisper/issues/28). Maintained by one person with heavy AI assistance; every change is reviewed by the maintainer.

## Start here

| You want | Read |
|---|---|
| Transcription in a Laravel app, through `laravel/ai` | [`laravel/README.md`](laravel/README.md) (the main entry point) |
| Transcription in plain PHP | [`php/README.md`](php/README.md) |
| To size and run workers | [`docs/operations.md`](docs/operations.md) |
| What is supported, by environment | [`docs/support-matrix.md`](docs/support-matrix.md) |
| Known shortcomings upstream, and our workarounds | [`docs/upstream.md`](docs/upstream.md) |
| To contribute | [`CONTRIBUTING.md`](CONTRIBUTING.md) |
| **Rust or Go** | Not in v1; planned. This repository's `rust/` and `go/` are placeholders until their tickets (milestone [#57](https://github.com/sussurrante/whisper/issues/57)) |
| **Laravel Rust or Laravel Go** | Not in v1; planned: a separate provider package for each framework ([ADR 0012](docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)) |

- [Planning map](https://github.com/sussurrante/whisper/issues?q=label%3Awayfinder%3Amap): open questions and decisions made so far, as GitHub issues.
- [`CONTEXT.md`](CONTEXT.md): the glossary (the domain's ubiquitous language).
- [`docs/adr/`](docs/adr/): architecture decision records.
- [`docs/planning/`](docs/planning/): research findings and throwaway prototype sources that back the decisions.

What the project claims about results: within one target and Native core version, the conformance suite compares each language package's Transcripts exactly with goldens produced through the Native core, and results can differ across targets. They can also depend on the host's C library, so v1 promises identity only within one target, core version and libm ([ADR 0005](docs/adr/0005-v1-targets.md)). Only PHP has a conformance driver so far.

## Layout

One monorepo ([ADR 0006](docs/adr/0006-native-core-delivery.md)):

| Path | What |
|---|---|
| `core/` | The Native core: a Rust workspace (`whisper-sys`, `whisper-core`, `whisper-cdylib`, `whisper-cli`, `xtask`) over whisper.cpp behind a JSON C ABI ([ADR 0002](docs/adr/0002-rust-native-core-json-abi.md)) |
| `spec/` | Prose specification, JSON Schemas, `registry.json`, conformance cases, fixtures and goldens ([ADR 0008](docs/adr/0008-declarative-conformance-shared-comparator.md)) |
| `php/` | The PHP Whisper SDK (read-only split for Packagist) |
| `laravel/` | The Laravel PHP provider (read-only split for Packagist) |
| `rust/` | The user-facing Rust crate (planned) |
| `laravel-rust/` | The Laravel Rust provider, a separate crate: a per-call helper for `laravel-rust`'s AI SDK (nothing released; directory and name provisional, [#66](https://github.com/sussurrante/whisper/issues/66)) |
| `laravel-go/` | The Laravel Go provider, a separate module: Whisper registered by name in `go.laravel.com`'s AI SDK (nothing released; directory and module path provisional, [#67](https://github.com/sussurrante/whisper/issues/67)) |
| `bench/` | The benchmark harness ([#22](https://github.com/sussurrante/whisper/issues/22)) |
| `go/` | The Go module, planned (read-only split to `sussurrante/whisper-go`, module path `github.com/sussurrante/whisper-go`) |

The Composer package names (`sussurrante/whisper`, `sussurrante/whisper-laravel`) are provisional until the release work names them ([#21](https://github.com/sussurrante/whisper/issues/21)). `rust/` and `go/` are placeholders until their own tickets, and the two new providers get their own directories and splits. Everyday tasks run through `cargo xtask` (see [`AGENTS.md`](AGENTS.md)).

## Licence

MIT. See [LICENSE](LICENSE).
