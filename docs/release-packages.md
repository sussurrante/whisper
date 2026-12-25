# Releasing the Rust, Go and Laravel Rust and Go packages

The checklist for the packages of [ADR 0012](adr/0012-rust-go-and-laravel-rust-go-providers.md), after the v1 release of [`release-v1.md`](release-v1.md) and independent of it: none of them blocks v1. Written for [#69](https://github.com/sussurrante/whisper/issues/69). **Nothing here was run, created, claimed, tagged or published by an agent** (hard rule 6): the repositories, the names, the tokens and the tags are the maintainer's. Everything the tree can draft is drafted, and what only the maintainer can do is marked as such. "Unverified" marks what this page could not confirm from the repository or from a read-only query.

`cargo xtask release readiness` shows what it can see, under the ids `rust-crate-*` (the crate, [`release-rust.md`](release-rust.md)) and `pkg-*` (the split repos). Both are counted apart and never hold the v1 verdict back.

## What is publishable where

| Package | Published as | Reaches users through | Split repo |
|---|---|---|---|
| Rust language package: crates `sussurrante-whisper-sys`, `sussurrante-whisper-core`, `sussurrante-whisper` | crates.io, uploaded from a checkout | the registry (it does not read git) | **None recommended** (below) |
| Go language package: module `github.com/sussurrante/whisper-go` | a `v*` tag on the split repo | the Go module proxy, which reads the split repo | `sussurrante/whisper-go` |
| Laravel Go provider: module `github.com/sussurrante/whisper-laravel-go` (provisional) | a `v*` tag on the split repo | the Go module proxy | `sussurrante/whisper-laravel-go` |
| Laravel Rust provider: crate `sussurrante-whisper-laravel-rust` (provisional) | crates.io | the registry | `sussurrante/whisper-laravel-rust` (suggested) |

### Repository names

- **The two Go repositories are not a free choice.** A module path is the repository path, and `go/go.mod` and `laravel-go/go.mod` already say `github.com/sussurrante/whisper-go` and `github.com/sussurrante/whisper-laravel-go`. Another name means changing the module path in `go.mod` and every import, before the first tag (afterwards the proxy keeps the path for good, unverified).
- **A split repo is called `whisper-<directory>`.** `close-prs.yml` takes the directory for its pointer from the name (`${REPO#sussurrante/whisper-}`), and `governance/check.py` fails if a guarded repo breaks it. So the provider's repo is `whisper-laravel-rust` for the directory `laravel-rust/`. Choosing another name means changing the directory, the guard, the copies and the staged workflow together.
- **The Rust language package needs no split repository, and a split would not build.** `rust/` depends on `../core/whisper-core` by path and that one on `../whisper-sys`, so a read-only copy of `rust/` is not self-contained, and crates.io takes an uploaded package, not a git URL. The three crates already name `https://github.com/sussurrante/whisper` as their `repository`. If you want a `whisper-rust` repo anyway, it needs a different split (it would have to carry `core/`), which is not drafted. **Decision for the maintainer: no `whisper-rust` repo, or say so here and it is dropped.**
- The Laravel Rust provider is the same: a split is optional for the registry. ADR 0012 asks for a read-only split like the PHP provider's, so one is staged; dropping it removes the entry from `governance/split-repos/split-packages.yml`, the `laravel-rust/` copy of `close-prs.yml` and `check.py`'s `NEW_SPLITS`.

## Names, and what was verified free (2026-12-24)

Read-only queries, one request each, on **2026-12-24**. A "free" name can be taken at any time and nothing was reserved: claim them together.

| Name | Where | Result on 2026-12-24 |
|---|---|---|
| `sussurrante-whisper-sys`, `sussurrante-whisper-core`, `sussurrante-whisper` | crates.io (`GET /api/v1/crates/<name>`) | 404 each: not published. (`sussurrante-whisper` was also 404 on 2026-12-23, [`release-rust.md`](release-rust.md).) |
| `sussurrante-whisper-laravel-rust` | crates.io | 404: not published. Provisional name, see the alternatives below. |
| `sussurrante`, `sussurrante-whisper-laravel`, `whisper-laravel-rust` | crates.io | 404 each (looked at as alternatives; `sussurrante-whisper-laravel` is the PHP provider's name on Packagist, not a crate). |
| `github.com/sussurrante/whisper-go`, `github.com/sussurrante/whisper-laravel-go` | the Go module proxy (`GET proxy.golang.org/<path>/@v/list`) | 404 each: the proxy knows no version. |
| `sussurrante/whisper-go`, `sussurrante/whisper-laravel-go`, `sussurrante/whisper-laravel-rust`, `sussurrante/whisper-rust` | GitHub (`gh api repos/<name>`) | 404 each. The org holds `whisper`, `.github`, `whisper-php`, `whisper-laravel`. |

What this does not show (unverified): crates.io's rules for names that differ only by `-` and `_`, or that are reserved or blocked; whether a name is held in a way the API does not show. For Go there is **nothing to claim**: "free" only means that no repository exists at that path and the proxy has no version. The first tag, once fetched by the proxy, fixes the path (the proxy keeps a version it has served, unverified here; the Go documentation is the place to confirm).

**Alternatives for the provider crate**, if you do not want `sussurrante-whisper-laravel-rust`: it says what it is, matches the PHP provider's `sussurrante/whisper-laravel` and the repo `whisper-laravel-rust`, and the crate name does not have to equal the repo name. The crate's `README.md` and `laravel-rust/AGENTS.md` say the name is provisional; changing it is one line in `Cargo.toml` plus those two files.

### What claiming means on crates.io

crates.io has no reservation: a name is claimed by the first `cargo publish`, which uploads a real version. The three crates of the language package are `publish = false` at `0.0.0` and the sys crate cannot be built from the registry yet (the prerequisite below), so **claiming early means publishing a version nobody can use**. That is the maintainer's choice to make (an alternative is to claim each name with the first real release). A published version can be yanked, never removed.

## Trusted Publishing for crates.io

Source: [RFC 3691](https://rust-lang.github.io/rfcs/3691-trusted-publishing-cratesio.html), read on 2026-12-24. **Unverified against crates.io's current documentation page**, which did not render when fetched; check the fields in the crate's settings page before relying on this.

- **The first publish of a crate cannot use it.** The RFC says a configuration "can only be created after an initial manual publishing of a crate". So each crate's first version is uploaded with an API token (scoped to publish a new crate, short-lived, revoked afterwards), then the crate's Trusted Publisher configuration is added.
- **Per crate** (crates.io, the crate's Settings, Trusted Publishing): the owning GitHub organisation (`sussurrante`), the repository (`whisper` for the three language-package crates; `whisper-laravel-rust` only if the provider is published from its split, otherwise `whisper` again), the workflow file name under `.github/workflows/`, and optionally an environment. Use the `release` environment: it already requires the maintainer's approval, so a publish waits for it.
- **In the workflow:** `permissions: id-token: write` on the publishing job only, the token exchange through the action the RFC names (`rust-lang/crates-io-auth-action`, pinned by commit SHA as `governance/check.py` demands of every action in `release.yml`; its current version is unverified), and `cargo publish` with the token in `CARGO_REGISTRY_TOKEN`.
- **The workflow does not exist.** `release.yml` must not contain `cargo publish` (`governance/check.py` fails it) and no other workflow publishes a crate. A separate `release-crates.yml`, triggered by hand or by a marker tag, running `cargo publish` for each crate in the order below, is part of the prerequisites. It is not drafted here: it is the one file whose first real run publishes, so it deserves its own dry run (`cargo publish --dry-run`, `cargo package --list`) and its own review. Its file name is what the Trusted Publisher configuration names, so choose it before configuring crates.io.

## Prerequisites a user of a crate or module needs first

These are open work, not maintainer steps. **I found no open ticket for them in the repository** (the GitHub issue list was not searched for each); say so if one exists.

1. **The Rust sys crate cannot yet download the pinned Native core** ([#61](https://github.com/sussurrante/whisper/issues/61), Resolution; [`release-rust.md`](release-rust.md) step 1). Today `core/whisper-sys/build.rs` builds the engine from the source that `cargo xtask core fetch` puts in the developer cache, or links a prebuilt `libwsp_engine.a` from `SUSSURRANTE_WHISPER_LIB_PATH`. **A crate installed from crates.io has neither, so `cargo build` of `sussurrante-whisper` fails for every user until a ticket makes `build.rs` download the per-target static archive of the core release.** [ADR 0006](adr/0006-native-core-delivery.md) specifies it: download, check the pinned SHA-256, skip on docs.rs and offline, honour `SUSSURRANTE_WHISPER_LIB_PATH` and `SUSSURRANTE_WHISPER_MIRROR`. It needs the pin of `core-v1.0.0` (the same `core-pin.json` as [`release-v1.md`](release-v1.md) step 8), so it can be built against `cargo xtask release dev-release` and the fake mirror now and pinned for real after the core release. **Do not publish `sussurrante-whisper-sys` before it.** `rust-crate-delivery` in `release readiness` stays pending until `build.rs` mentions `SUSSURRANTE_WHISPER_MIRROR`; the same gap blocks `sussurrante-whisper-laravel-rust` for a user, since it builds the language package.
2. **The Laravel Rust provider's dependency on the language package has a path and no version** (`laravel-rust/Cargo.toml`: `sussurrante-whisper = { path = "../rust", .. }`). `cargo publish` refuses a path-only dependency. Before its first release add `version = "<the language package's version>"` next to the path; the split then drops the path (`.github/scripts/split-package.sh`), and `split-package.sh --release-check laravel-rust` says exit 3 until the version is there. It also needs the language package published first. Its `Cargo.toml` has no `repository` and `readme` key either (the language package's has): add them with the name decision. Its `Cargo.lock` is committed and keeps the path source; the split does not regenerate it (a library's lockfile is ignored by its users, unverified here).
3. **The Laravel Go provider requires `whisper-go v0.0.0`** with a `replace` to `../go`. The split drops the replace, so before its first release: tag `whisper-go`, let the proxy serve it, change the requirement in `laravel-go/go.mod` to that version (the replace still applies in the monorepo, so nothing changes there), and `split-package.sh --release-check laravel-go` then passes. The split's `go.sum` has no line for `whisper-go`, because the monorepo's `go.sum` has none (a replaced module needs none). Whoever builds the split repo by itself needs `go mod download` first; a user who adds the module gets the lines from their own `go get` (unverified: no one has done it with a real release).
4. **The Go module needs its pin committed** (`go/resources/core-pin.json`, [`releasing.md`](releasing.md#committing-the-pin-file), `release-v1.md` step 8). It is **not copied by the split**: it is committed under `go/resources/`, which the split mirrors, so the split carries it as it carries every file. `split-package.sh --release-check go` refuses a tag without it (or with a dry run's pin), because the module would then report the core as unpinned. The Go split leaves out `go/conformance-driver/` and nothing else.
5. **The split repos need the token's reach.** `SPLIT_PUSH_TOKEN` was made for `whisper-php` and `whisper-laravel`. It must also write to the three new repos (edit the token's repository access, or make a second token and a second secret name in the staged workflow), and still not to the monorepo.

## The ordered checklist

**Done 2026-12-25, at the maintainer's instruction:** B, C, D and E, all at 0.1.0 (core and sys crates at 1.0.0). Still open from A: the token's reach and the staged workflow, so the three new split repos do not update by themselves.

Boxes are the maintainer's. The ones about the language package's crates wait for the prerequisite above; the Go ones do not need the Rust work, and the other way round.

### A. Governance, once ([`governance/README.md`](../governance/README.md), "New packages")

- [ ] **Decide** the repositories (above): `whisper-go` and `whisper-laravel-go` (fixed by the module paths), the provider's repo (`whisper-laravel-rust` suggested, or dropped), no repo for the Rust language package (or a decision to build a split of it). Decide the crate name of the provider.
- [ ] Create the repositories you kept: public, empty, no README, Issues off.
- [ ] Widen `SPLIT_PUSH_TOKEN` to them and run `governance/split-packages-wizard.sh`, which checks the reach (not the monorepo), runs the first split, checks each split repo's content (`go.mod` at the root, no `conformance-driver/`, the provider's replace or path line gone) and the auto-close.
- [ ] Copy `governance/split-repos/split-packages.yml` to `.github/workflows/split-packages.yml` (a normal change; `check.py` keeps the two identical) when the repos exist. Until then nothing pushes.
- [ ] Decide the tag names for the monorepo's markers and extend `governance/rulesets/release-tags.json` if you want them protected like the others (below), then re-import it.

### B. The Go language package (after `release-v1.md` step 8, so the pin exists)

- [ ] `.github/scripts/split-package.sh --release-check go <marker tag or HEAD>` exits 0.
- [ ] Tag the marker on `main`: `git tag go/v1.0.0 && git push origin go/v1.0.0` (`go/v*` is already in the tag ruleset; the module path is not under it, so the proxy ignores the tag). The version is yours to choose; nothing in the repository fixes it at 1.0.0.
- [ ] Tag the split repo on the commit the split made of that same tree, with the ancestry check of [`release-v1.md`](release-v1.md) step 9:
  ```
  sha=$(.github/scripts/split-package.sh go go/v1.0.0)
  git fetch https://github.com/sussurrante/whisper-go.git main
  git merge-base --is-ancestor "$sha" FETCH_HEAD && echo "on main"   # must say "on main"
  git ls-tree -r --name-only "$sha" | grep -c '^conformance-driver/'  # must print 0
  git show "$sha:resources/core-pin.json" | cmp - go/resources/core-pin.json
  git push https://github.com/sussurrante/whisper-go.git "$sha:refs/tags/v1.0.0"
  ```
  Check the content **before** the push: a tag the proxy has fetched stays.
- [ ] From a scratch directory: `go list -m github.com/sussurrante/whisper-go@v1.0.0`, then a program that calls `whisper.New` and `w.Core().Status()`; `go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper install` against the real release.

### C. The Rust language package (after `core-v1.0.0` and the delivery prerequisite)

- [ ] `build.rs` downloads the pinned core (prerequisite 1); `rust-crate-delivery` passes; CI runs a build with no `SUSSURRANTE_WHISPER_LIB_PATH` and no dev cache (a clean `cargo package` build is the dry run).
- [ ] Set the versions: the sys and core crates at the core version, the language package at its own, its `=` pin to the core. Remove `publish = false` from the three crates and the workspace (`rust-crate-publish`).
- [ ] Publish the first version of each crate with a short-lived token, in this order: `sussurrante-whisper-sys`, `sussurrante-whisper-core`, `sussurrante-whisper` (each waits for the registry to index the one before). `cargo package` of each is the dry run. This claims the names. Revoke the token.
- [ ] Add the Trusted Publisher configuration to each crate (above), with the `release` environment, once the publish workflow exists.
- [ ] Tag the marker (`rust-v<version>`, a family the ruleset does not cover yet).
- [ ] `cargo new` in a scratch directory, `cargo add sussurrante-whisper`, `cargo run` a transcription with the real core.

### D. The Laravel Go provider (after B)

- [ ] Prerequisite 3 done: `--release-check laravel-go` exits 0.
- [ ] Marker tag `laravel-go-v0.1.0` (a family the ruleset does not cover yet), then the split-repo tag with the same recipe as B (`--prefix` is `laravel-go`, repo `whisper-laravel-go`, tag `v0.1.0`; ADR 0012 says `0.x`).
- [ ] From a scratch Laravel Go application: `go get github.com/sussurrante/whisper-laravel-go@v0.1.0`, then the provider's README example.

### E. The Laravel Rust provider (after C)

- [ ] Prerequisite 2 done: `--release-check laravel-rust` exits 0.
- [ ] Publish `sussurrante-whisper-laravel-rust` as in C, marker tag `laravel-rust-v0.1.0`, split tag on `whisper-laravel-rust` (same recipe, `v0.1.0`).
- [ ] From a scratch `laravel-rust` application: add the crate, run the README's helper.

### Tag families

`governance/rulesets/release-tags.json` covers `core-v*`, `php-v*`, `laravel-v*` and `go/v*`. It was imported on 2026-12-22 (`ruleset-imported` is the check; confirm with `gh api repos/sussurrante/whisper/rulesets`). The markers `rust-v*`, `laravel-go-v*` and `laravel-rust-v*` are not covered, and `release readiness`'s tag check does not look at them. Nothing starts from them (no workflow triggers on a tag but `core-v*`), so an unprotected one is not a hole today. It becomes one when a publishing workflow is triggered by a marker: extend the ruleset (and re-import it) before that. Not changed here, because it changes a file you have already imported.
