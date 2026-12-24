# Contributing

This project is **maintained by one person with heavy AI assistance; every change is reviewed by the maintainer.** That is the whole of the maintainer's AI disclosure: it is made once, here and in the [README](README.md), and not on each commit ([ADR 0011](docs/adr/0011-ai-assisted-contributions-accepted-with-accountability.md)).

Thank you for helping. Start with [`CONTEXT.md`](CONTEXT.md), the glossary: issues, code, docs and commit messages use its terms, and avoid the ones it lists under _Avoid_.

## Where things go

- **Issues and pull requests go to the monorepo, [`sussurrante/whisper`](https://github.com/sussurrante/whisper).** The package repositories (`whisper-php`, `whisper-laravel`, and, staged and not yet live, `whisper-go`, `whisper-laravel-go` and `whisper-laravel-rust`) do not all exist yet; once created (see [`governance/README.md`](governance/README.md)) they will be read-only splits of `php/`, `laravel/`, `go/`, `laravel-go/` and `laravel-rust/`, with issues disabled and pull requests closed automatically.
- **Bugs:** use the bug-report form. It asks for the output of `php artisan whisper:doctor` (or the SDK's `environment()`), your target and your package versions; reports without them are slow to act on.
- **Security:** do not open a public issue. Use [private vulnerability reporting](https://github.com/sussurrante/whisper/security/advisories/new); the policy is `SECURITY.md` in the organisation's `.github` repository.
- **Conduct:** the Contributor Covenant 3.0, in the same place.
- **Support:** there is one maintainer and no SLA. Issues are read and answered when the maintainer can.

## Three paths

### 1. PHP, Laravel (and later Go): no Rust toolchain needed

The PHP packages install the pinned, released Native core; you do not build it. That is the intent: **until the first core release exists** (none does yet), the `native` suite needs a locally built core, `cargo build -p sussurrante-whisper-cdylib`, plus `cargo xtask core fetch`.

```sh
cd php          # or laravel
composer install
composer test             # PHPUnit (the `native` suite skips without a built core)
composer format:check     # Pint
composer lint             # php -l
```

Use a PHP with ext-ffi for the `native` suite (the `php` on your `PATH` may have none). The nested `php/AGENTS.md` and `laravel/AGENTS.md` list the suites and what each needs. A change that needs work in the Native core goes in as a **core pull request first**; the package change follows once the core has it.

### 2. The Native core: Rust, C++ and `cargo xtask`

Everyday tasks run through `cargo xtask` from anywhere in the repo ([`AGENTS.md`](AGENTS.md) has the full table; `cargo xtask --help` lists them):

```sh
cargo xtask core fetch                    # the engine source, the base model and a fixture, into the cache
cargo xtask core build                    # the Native core
cargo xtask conformance core              # the core reference driver and the comparator
cargo xtask conformance php               # a language package through its public API
cargo xtask mirror                        # the fake mirror that stands in for Hugging Face and GitHub Releases
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test    # in core/
```

- A **local build is the unverified tier**: release targets are built in `manylinux_2_28` by the published scripts in `.github/scripts/`, and checked by CI on all three targets. A local build never produces goldens.
- **Goldens are only written by `cargo xtask conformance core --bless`**, and committed as CI produced them; never edit one by hand. A change that alters output bytes is a core minor with a drift report the maintainer signs off ([`docs/releasing.md`](docs/releasing.md)).
- The Decoding profile and the output path change only in such a minor.
- Every workaround for a shortcoming in a project we depend on gets a row in the [upstream gap register](docs/upstream.md), in the same change that adds it.

### 3. The specification

The [specification](spec/README.md) is prose, JSON Schemas, `spec/registry.json` and declarative conformance cases (JSON, not code), judged by one comparator.

- Check your change with `cargo xtask spec check` and `cargo xtask conformance fixtures --check`.
- `spec/registry.json` is the source of truth for the Model registry: change `spec/registry-generate.sh`, rerun it, and `cargo xtask registry sync`. Never edit a copy of it elsewhere.
- Documentation changes: the docs are Markdown only. Links from a package README to `docs/` are absolute GitHub URLs, because relative links break in the split repositories and on Packagist; `python3 -I governance/docs_check.py` checks that, the links, that every draft the upstream register names exists and is listed in `docs/upstream-drafts/README.md`, and that no document quotes a figure the project has not measured. Quote a figure only with its hardware and engine commit, from a committed measurement, and where it would come from the benchmark's published run say that it is pending ([`bench/README.md`](bench/README.md)).

## Pull requests

- Open a draft or a small, focused pull request that links the issue it resolves. Commit messages are imperative.
- Test first where there is behaviour, through public interfaces.
- The pull request template asks whether you used AI tools for a substantial part of the change.

## AI-assisted contributions

AI-assisted contributions are welcome, **with accountability** ([ADR 0011](docs/adr/0011-ai-assisted-contributions-accepted-with-accountability.md)):

- You must have reviewed, tested and understood every line, and be able to explain it in review.
- Disclose substantial AI use in the pull request template.
- A description may be AI-assisted, but it must be accurate.
- Pull requests opened by unattended agents, and mass-opened pull requests, are closed without review.

Going outward is stricter. Our upstreams (whisper.cpp, `laravel/ai`) restrict AI-written contributions, and anything posted to another project's tracker is written by the maintainer personally. Agents working in this repository never post to third-party trackers or repositories; they draft the text into a file ([`docs/upstream-drafts/`](docs/upstream-drafts/README.md)).

## Licence

The project is MIT. Contributions are **inbound = outbound**: you offer your contribution under the MIT licence the project is published under, with no DCO sign-off and no CLA.
