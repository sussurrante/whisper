# Agent notes

Maintained by one person with heavy AI assistance; the maintainer reviews every change ([ADR 0011](docs/adr/0011-ai-assisted-contributions-accepted-with-accountability.md)).

## Read first

[`CONTEXT.md`](CONTEXT.md) (the glossary) and [`docs/adr/`](docs/adr/), before any planning, design or code. Use the glossary's terms; avoid the ones it lists under _Avoid_. Then the nested `AGENTS.md` of the directory you work in. The [support matrix](docs/support-matrix.md) says what v1 supports.

Planning is complete (the spec map, [#23](https://github.com/sussurrante/whisper/issues/23), is closed). The build runs from the tracking issue [v1 build: Native core + PHP SDK + Laravel provider (#28)](https://github.com/sussurrante/whisper/issues/28): its sub-issues are the work items, with native blocked-by. Find, claim and resolve them with the wayfinding commands below. Issues labelled `hitl` need the maintainer.

## Hard rules

Violating one is a failure ([#27](https://github.com/sussurrante/whisper/issues/27) Q11).

1. **No hand-edited goldens.** Goldens are only produced by the tool that generates them.
2. **No edits to the split repos or to copies of `registry.json`.** Edit only the source of truth in this monorepo.
3. **No Decoding profile or output-path change** outside a core minor with a drift report.
4. **Glossary terms first.** Use `CONTEXT.md`'s words in code, docs, commits and issues.
5. **No posting to third-party trackers or repos.** Draft the text into a file; the maintainer posts it.
6. **No tags and no publishing.** No git tags, no crates.io, Packagist or GitHub release publishing.
7. **Every workaround gets a row** in the upstream gap register ([`docs/upstream.md`](docs/upstream.md)).

## Monorepo map

| Path | What |
|---|---|
| `core/` | The Native core: Rust workspace (`whisper-sys`, `whisper-core`, `whisper-cdylib`, `whisper-cli`, `xtask`) |
| `spec/` | Specification, schemas, `registry.json`, conformance cases, fixtures, goldens |
| `php/` | PHP Whisper SDK (read-only split for Packagist) |
| `laravel/` | Laravel PHP provider (read-only split for Packagist) |
| `rust/` | The Rust language package, crate `sussurrante-whisper`, and its conformance driver ([ADR 0012](docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)) |
| `go/` | The Go language package, module `github.com/sussurrante/whisper-go` (read-only split later), and its conformance driver ([ADR 0012](docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)) |
| `laravel-rust/` | The Laravel Rust provider (per-call helper), its own Cargo workspace, not a member of the root one ([ADR 0012](docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)) |
| `laravel-go/` | The Laravel Go provider, module `github.com/sussurrante/whisper-laravel-go` (provisional), its own module (`go 1.27`) with a `replace` to `go/`; read its `AGENTS.md` ([ADR 0012](docs/adr/0012-rust-go-and-laravel-rust-go-providers.md)) |
| `bench/` | Benchmark: plan, summariser and `whisper-cli` baseline runner, runbook, published results |
| `governance/` | Staged org and repo governance files, with the maintainer's manual steps |
| `docs/` | ADRs, support matrix, upstream gap register, planning record |

The Laravel Rust and Laravel Go providers are each a separate crate or module in its own directory: `laravel-rust/` is built ([#66](https://github.com/sussurrante/whisper/issues/66); its own Cargo workspace, read its `AGENTS.md`), the Go one is [#67](https://github.com/sussurrante/whisper/issues/67); the milestone is [#57](https://github.com/sussurrante/whisper/issues/57).

## Everyday tasks

| Task | Command (from anywhere in the repo unless noted) |
|---|---|
| List the tasks `cargo xtask` offers | `cargo xtask --help` |
| Fetch the engine source, `base` model and fixture into the cache | `cargo xtask core fetch` |
| Build the Native core | `cargo xtask core build` |
| Run the core reference driver and the comparator | `cargo xtask conformance core` |
| Regenerate this core version's goldens (the only way to write one) | `cargo xtask conformance core --bless` |
| Check the generated conformance fixtures | `cargo xtask conformance fixtures --check` |
| Run conformance for the PHP SDK (builds the cdylib and the CLI, packs and pins them as its own never-published release, serves it from the mirror, runs the `core-install` group; `PHP=` a binary with ext-ffi; needs `composer install` in `php/`; `--adapter process` runs the same cases through the process adapter, any PHP, and `php php/tests/conformance/adapters_agree.php target/conformance/php.jsonl target/conformance/php-process.jsonl` proves the two agree) | `cargo xtask conformance php` |
| Run conformance for the Rust crate (its driver runs the cases through the crate's public API, library adapter, the model-management cases against the fake mirror; judged against this target's goldens; `SUSSURRANTE_WHISPER_RUST_DRIVER=` a prebuilt driver) | `cargo xtask conformance rust` |
| Run conformance for the Go module (builds the cdylib and CLI and the driver, `go/conformance-driver`, with `CGO_ENABLED=0`; packs and pins the core as its own never-published release and serves it from the mirror, as the PHP run does; `GO=` a Go 1.26+ binary, `SUSSURRANTE_WHISPER_GO_DRIVER=` a prebuilt driver) | `cargo xtask conformance go` |
| Go module tests (the native ones need the built cdylib and `cargo xtask core fetch`; skipped without) and the PHP-and-Go install interop check (`PHP=` a binary with ext-ffi) | `go test ./...` (in `go/`) / `go/tests/interop.sh` |
| Rust crate tests (the model-backed ones need `cargo xtask core fetch`; the PHP interop ones also PHP and `composer install` in `php/`) | `cargo test -p sussurrante-whisper -- --include-ignored` |
| PHP tests (the `native` suite needs the built cdylib and `cargo xtask core fetch`; skipped without) | `composer test` (in `php/`) |
| Serve the fake mirror (`--fake DIR` for tiny fake models; `--help` for the flags; CI's prebuilt `mirror` artifact is Linux x86-64, other targets build it with `cargo build -p sussurrante-whisper-conformance --bin mirror`) | `cargo xtask mirror` |
| Release rules without the engine: patch reproduces the previous sealed goldens; nothing sealed without its tag | `cargo xtask release check-patch` / `check-seals` |
| Drift report between two core versions' goldens (the maintainer signs it off) | `cargo xtask release drift --previous <v> --new <v>` |
| Run conformance on a release artefact: the shipped CLI, the shipped cdylib (PHP driver) | `cargo xtask conformance cli --cli <path>` / `conformance php --core-dir <dir>` |
| Release pipeline (archives, notices, pin file, sealing; dry run, tag): read before touching `release.yml` | [`docs/releasing.md`](docs/releasing.md) |
| Pack a built core directory as its own never-published release for a test (archive under `<out>/core-v<version>/` for the fake mirror's `--core-dir`, pin file for `SUSSURRANTE_WHISPER_TEST_PIN`); the Laravel success bar uses it (`.github/scripts/laravel-success-bar.sh`) | `cargo xtask release dev-release --out <dir>` |
| Benchmark (#48; INDICATIVE output in `target/bench/`; `--publish --machine <name>` is the maintainer's published run: read [`bench/README.md`](bench/README.md), agents never publish figures) | `cargo xtask bench --quick` (`PHP=` a binary with ext-ffi) |
| Laravel Herd check (#52; the maintainer's one run on a Mac with Herd: read [`docs/herd-check/README.md`](docs/herd-check/README.md); agents never run it and never change the Herd row) | `docs/herd-check/herd-check.sh [--core-dir DIR]`; its fakes-based test: `docs/herd-check/test.sh` |
| Check spec schemas against their examples | `cargo xtask spec check` |
| Is the tree ready for the first v1 release (#53)? Read-only: pass / pending / unknown / FAIL per prerequisite; exits 1 only on a FAIL; never tags, fetches or writes; `--offline` skips GitHub. The ordered checklist is [`docs/release-v1.md`](docs/release-v1.md) | `cargo xtask release readiness` |
| Check the docs (package READMEs: no relative links; links resolve; operations figures equal docs/measurements/37; no comparison wording) and its tests | `python3 -I governance/docs_check.py` / `python3 governance/test_docs_check.py` |
| Test the split of the Go packages and the Laravel Rust provider; check a tree can be tagged | `python3 governance/test_split_package.py` / `.github/scripts/split-package.sh --release-check <prefix>` |
| Laravel Rust provider tests (own workspace: run in `laravel-rust/`; the model-backed ones need `cargo xtask core fetch --model tiny`; Rust 1.99+) | `cargo test -- --include-ignored` (in `laravel-rust/`) |
| Laravel Go provider tests (own module: run in `laravel-go/`; the real-core ones need `cargo build -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli` and `cargo xtask core fetch --model tiny`; Go 1.27+) | `go test -count=1 ./...` (in `laravel-go/`) |
| Rust format check | `cargo fmt --all --check` (in `core/`) |
| Rust lint | `cargo clippy --all-targets -- -D warnings` (in `core/`) |
| Rust tests | `cargo test` (in `core/`) |
| PHP format check / fix | `composer format:check` / `composer format` (in `php/` or `laravel/`) |
| PHP syntax lint | `composer lint` (in `php/` or `laravel/`) |

`cargo xtask` subcommands that say "not implemented" are stubs until their tickets land: they exit non-zero with "not implemented". CI (`.github/workflows/ci.yml`) runs the format and lint tasks.

## Working rules

- Work in a git worktree on a `build/<ticket>-<slug>` branch; never commit on `main`. Commit messages are imperative and reference the ticket (`(#N)`).
- Large downloads (whisper.cpp sources, models, audio, builds, `vendor/`) stay git-ignored.
- Two cache variables, easy to confuse: `SUSSURRANTE_WHISPER_CACHE` is the **model cache root** that the language packages read (`<root>/models/<id>/<sha256>.bin`); `SUSSURRANTE_WHISPER_CACHE_DIR` is the **tooling's flat dev cache** (`cargo xtask core fetch`, the mirror's `--models`, the drivers: `models/ggml-*.bin`, `engine/`, `fixtures/`). Both default to `~/.cache/sussurrante-whisper`, so the flat files sit next to the package layout; the packages ignore them. Never point one at the other's directory on purpose.
- Test first where there is behaviour; test through public interfaces.
- If the record (an ADR, the glossary, a ticket resolution) turns out wrong, amend it in the same change and say so.

## Wayfinding (GitHub Issues on `sussurrante/whisper`)

Use the `gh` CLI. `R=sussurrante/whisper`.

- **Map:** the open issue labelled `wayfinder:map`. None is open today: the spec map, [#23](https://github.com/sussurrante/whisper/issues/23), is closed. For the build, the map role is played by the tracking issue [#28](https://github.com/sussurrante/whisper/issues/28) (`build:tracking`); use `28` for `<map>`.
  `gh issue list -R $R -l wayfinder:map`
- **Tickets:** native **sub-issues** of the map, each labelled with exactly one of `wayfinder:research`, `wayfinder:prototype`, `wayfinder:grilling` or `wayfinder:task`. Body: a `## Question` section.
  - Create: `gh issue create -R $R -t "<title>" -l wayfinder:<type> -b "<body>"`, then attach it to the map:
    `gh api -X POST repos/$R/issues/<map>/sub_issues -F sub_issue_id=$(gh api repos/$R/issues/<n> --jq .id)`
  - List: `gh api repos/$R/issues/<map>/sub_issues --paginate --jq '.[] | [.number, .state, (.assignee.login // "-"), .title] | @tsv'`
- **Blocking:** native issue dependencies (create the issues first, then wire them).
  - Add: `gh api -X POST repos/$R/issues/<blocked>/dependencies/blocked_by -F issue_id=$(gh api repos/$R/issues/<blocker> --jq .id)`
  - Read: `gh api repos/$R/issues/<n>/dependencies/blocked_by --jq '.[] | [.number, .state] | @tsv'`
- **Claim:** `gh issue edit <n> -R $R --add-assignee @me`, **before** any work. The assignee is the claim.
- **Frontier:** open sub-issues of the map with no assignee and no open blocker:
  ```sh
  gh api repos/$R/issues/<map>/sub_issues --paginate \
    --jq '.[] | select(.state=="open" and .assignee==null and (.issue_dependencies_summary.blocked_by // 0)==0) | [.number, .title] | @tsv'
  ```
- **Resolve:** post the answer as a comment headed `## Resolution (<date>)`, close the issue (`gh issue close <n> -R $R`), then append one line to the map's **Decisions so far**: `- [<ticket title>](<issue url>): <one-line gist>`. Edit the map body with `gh issue view <map> -R $R --json body --jq .body > map.md`, edit it, then `gh issue edit <map> -R $R -F map.md`. Other sessions may edit it concurrently, so re-read the body immediately before writing.
- **Out of scope:** close the ticket as `not planned` and add one line to the map's **Out of scope**.

### Assets

- **Research** findings: `docs/planning/research/<slug>.md`, written by a background `/research` agent on a `research/<slug>` branch. The ticket links to the file. Merge the branch to `main` once the ticket resolves.
- **Prototypes:** throwaway, under `docs/planning/prototypes/<slug>/`. Commit sources, scripts, READMEs and small result logs only. Models, audio, builds and vendored trees are git-ignored. A prototype is never promoted to production code.
- **ADRs:** `docs/adr/NNNN-<slug>.md`, linked from the ticket that accepted them.

Links in issue bodies are absolute GitHub URLs. Relative links don't resolve in issues.
