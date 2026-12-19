# sussurrante/whisper

Local Whisper speech-to-text for PHP, Rust and Go, held to one shared behavioural specification, plus a `laravel/ai` transcription provider. No separate service to operate.

**Status: planning complete; build not started.** There is no code yet. This repo holds the specification effort: the decision record, the glossary, the support matrix and the closed planning map. The build is a separate, later effort driven from this record.

- [Planning map](https://github.com/sussurrante/whisper/issues?q=label%3Awayfinder%3Amap): open questions and decisions made so far, as GitHub issues.
- [`CONTEXT.md`](CONTEXT.md): the glossary (the domain's ubiquitous language).
- [`docs/adr/`](docs/adr/): architecture decision records.
- [`docs/support-matrix.md`](docs/support-matrix.md): what v1 intends to support, by support tier.
- [`docs/planning/`](docs/planning/): research findings and throwaway prototype sources that back the decisions.

## Planned layout

One monorepo ([ADR 0006](docs/adr/0006-native-core-delivery.md)):

| Path | What |
|---|---|
| `core/` | The Native core: a Rust workspace over whisper.cpp behind a JSON C ABI ([ADR 0002](docs/adr/0002-rust-native-core-json-abi.md)) |
| `spec/` | Prose specification, JSON Schemas, `registry.json`, conformance cases, fixtures and goldens ([ADR 0008](docs/adr/0008-declarative-conformance-shared-comparator.md)) |
| `php/` | The PHP Whisper SDK (read-only split for Packagist) |
| `laravel/` | The Laravel provider (read-only split for Packagist) |
| `rust/` | The user-facing Rust crate |
| `go/` | The Go module, deferred (read-only split to `sussurrante/whisper-go`, module path `github.com/sussurrante/whisper-go`) |

The directory names are provisional until the build effort creates them.

## Licence

MIT. See [LICENSE](LICENSE).
