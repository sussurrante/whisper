# The first v1 release: a checklist

The maintainer's run of [#53](https://github.com/sussurrante/whisper/issues/53): spec 1.0, the Native core, the PHP SDK, the Laravel provider, Packagist. Written so the release is a checklist, not archaeology. **Nothing here was run by an agent**: no tag, no Release, no Packagist registration, no split repo, no spec freeze, no version bump (hard rule 6). The per-core mechanics are in [`releasing.md`](releasing.md); this page orders the whole release and says what stands in the way.

Run this as the gate before step 0 and again before step 6 (the tag). It describes the tree *before* the first tag: from step 6 on, the tag, Release and seal checks `FAIL` by design (a tag now exists; the goldens are sealed), so use `cargo xtask release check-seals` and `pin-file --check` for steps 7 and 8:

```
cargo xtask release readiness            # read-only; --offline skips GitHub and the remote
```

It prints `pass`, `pending` (not done yet), `unknown` (could not look: offline, no `gh`, no permission) or `FAIL` (a violated invariant, such as a tag that already exists) per prerequisite, and exits 1 only on a `FAIL`. It only reads: the working tree, local git, `git ls-remote --tags origin`, and `gh api --method GET`. It never fetches, writes or tags. Local tags and `origin/main` come from the clone at `--root` (which must be the top of its work tree, or those checks say `unknown`); remote tags and every GitHub check come from `--repo` (default `sussurrante/whisper`, validated as `owner/name`). It cannot see your decisions (below).

## 1. Readiness today

Checked online on 2026-12-22 against `main` at `e63019d` (116 check runs read over two pages: 103 succeeded, 11 skipped, 2 still running; the two macOS runs that had failed there, `macos-release` in CI run 51007904912 and `core (macos-arm64)` in Laravel run 51007904839, were runner cancellations, and their re-runs were in progress). "Check" is the id the command prints.

### Checked by the command

| Check | Status | What it says |
|---|---|---|
| `tags-local`, `tags-remote`, `releases` | pass | No `core-v*`, `php-v*`, `laravel-v*`, `go/v*` or `v<digit>…` tag, here or on origin, and no GitHub Release. Any of them is a `FAIL`: the release has started or something is wrong. |
| `core-version` | pending | `Cargo.toml` is at `0.0.0`. The glibc/libm decision is made (weak promise, ADR 0005); set `1.0.0` at step 2. |
| `goldens` | pass | Core `0.0.0` has unsealed goldens for the three targets. Core `1.0.0` has none yet: CI blesses them (step 3). |
| `pin-file` | pending | No `php/resources/core-pin.json`. Expected until `core-v1.0.0` exists (step 8). |
| `spec-version` | pass | `spec/wire-format.md` and the PHP conformance manifest both say 1.0. That is not the freeze (step 1). |
| `package-constraints` | pass | The provider requires `sussurrante/whisper ^1.0`, its path-repository alias is `1.0.0`, and neither `composer.json` has a `version` key (Packagist reads the tag). |
| `upstream-rows` | pending | All five drafts in `docs/upstream-drafts/` have their register row in [`upstream.md`](upstream.md); all five say "not yet reported" ([#51](https://github.com/sussurrante/whisper/issues/51): the maintainer posts them). |
| `ruleset-file` | pass | `governance/rulesets/release-tags.json` is a tag ruleset over the four families. |
| `release-report` | pending | Nothing attaches a conformance report to a release (gap 1 below). On the interim route this stays the one accepted pending, so `READY` is never printed. |
| `herd-check` | pending | The Herd row still says "not yet run" ([#52](https://github.com/sussurrante/whisper/issues/52)). |
| `rust-crate-*` (four checks) | pending | The Rust crate, counted apart: they never hold the v1 verdict back, and the command prints a `Rust crate:` verdict line of its own. `metadata` (manifest fields, the sys and core crates' combined licence expression) passes; `names`, `delivery` and `publish` are pending, each saying what is left ([`release-rust.md`](release-rust.md)). |
| `pkg-*` (four checks) | pending | The Go packages' and the Laravel Rust provider's split repos, counted apart like the Rust crate (ADR 0012): `pkg-split-live` (the split of `go/`, `laravel-go/` and `laravel-rust/` is staged, not live) and `pkg-repo-whisper-go`, `pkg-repo-whisper-laravel-go`, `pkg-repo-whisper-laravel-rust` (does the repo exist). They print their own `New packages:` verdict line and never hold the v1 verdict back. Added by [#69](https://github.com/sussurrante/whisper/issues/69); not in the counts of the line below, which were taken before. [`release-packages.md`](release-packages.md) says what is left. |
| `bench-figures` | pass | `bench/results/` holds the published run for `linux-x86_64-v3` (`0.0.0/linux-x86_64-v3/`, [#48](https://github.com/sussurrante/whisper/issues/48)). The check only looks for the directory: `linux-arm64-v8.2` and `macos-arm64` have no figures yet (they need their own machines). |
| `ci-main` | pending | All check runs of `main` HEAD, read page by page, none failed; two were still running after a re-run. `FAIL` if any check run failed or was cancelled (re-run those). |
| `ruleset-imported` | pending | `gh api repos/sussurrante/whisper/rulesets` returns `[]`. |
| `environment-release` | pending | No `release` environment (it must have a required reviewer, or `publish` runs unattended: `FAIL` without one). |
| `repo-.github`, `repo-whisper-php`, `repo-whisper-laravel` | pending | None exists: the org holds only `whisper`. |
| `secret-split-push-token` | pending | `SPLIT_PUSH_TOKEN` is not set, so Split is a no-op. |

At the time of writing: 8 pass, 12 pending, 0 unknown, 0 fail.

### Not checkable: maintainer actions and decisions

| Item | Source | State |
|---|---|---|
| **#53's open blockers per the issue graph:** #49 (its box waits on #48's published figures, so #48 blocks #53 through it), #50, #51, #52 | [#53](https://github.com/sussurrante/whisper/issues/53) blocked-by | All four are open. Suggestions, yours to decide: #51's posts and #52's Herd run change no byte and no row but "not yet reported" and "Unverified", so you could release without them and say so in the notes; #49 and #48 need the published run on named hardware; #50 is a technical blocker (below). |
| Org and repo governance created (`.github` repo, code-of-conduct contact, split repos, PAT, Split run, test PR) | [#50](https://github.com/sussurrante/whisper/issues/50), [`governance/README.md`](../governance/README.md) | Drafts only; the checklist there is untouched. |
| Ruleset's bypass list shows "Repository admin" only (`actor_id: 5` is unconfirmed) | #40 Resolution, `governance/README.md` | Open until you import it. |
| #48 published figures | [`bench/README.md`](../bench/README.md) | Figures for `linux-x86_64-v3` are published under `bench/results/0.0.0/linux-x86_64-v3/`; `linux-arm64-v8.2` and `macos-arm64` are still missing (they need their own machines). Blocks #49's box 1, so #53 through it, until those are in or the maintainer decides otherwise. |
| #52 Herd result | [`herd-check/README.md`](herd-check/README.md) | Pending; a blocker per the graph. It changes one row of the support matrix. |
| #51 upstream reports | [`upstream-drafts/README.md`](upstream-drafts/README.md) | Drafts only; a blocker per the graph. Replace each "not yet reported" cell after posting. |
| Spec freeze | #12, ADR 0008 | Not done; the rule is decided (step 1), the commit is yours. |
| The decisions of the Resolution comments | next section | Nine were decided on 2026-12-22 (the "Decided" table); the rest are open. |

## 2. Gaps this review found

1. **No release report is attached by anything.** [#12](https://github.com/sussurrante/whisper/issues/12) Q11 and #53's scope want a machine-readable conformance report (cases × environment × outcome) on each release. `release.yml` runs conformance on the exact archives, but it only prints the result to the job log, and `.github/scripts/publish-release.sh` uploads the archives, `SHA256SUMS`, `core-pin.json` and the sealed goldens, nothing else. No workflow exists for `php-v*` or `laravel-v*`. `release readiness` says pending until `publish-release.sh` names a `conformance-report` file. Not patched here: changing `release.yml` needs another dry run. **Decide before step 6**: a follow-up ticket that makes the comparator emit the report, uploads it as an artefact of each conformance job and adds it to the publish set; or the interim below.
   - *Interim:* after the core release, save each target's conformance output from the release run's logs as text files and `gh release upload core-v1.0.0 <files>`; for the packages, link the CI run in the release notes. Say that it is not machine-readable.
2. **Split repo tags have no tooling.** `split.yml` pushes branches only ("tags belong to the release ticket"). A `v1.0.0` tag on a split repo must point at the commit the split produced for the monorepo tag's commit, or it lands off `main`. The split is deterministic, so step 9 gives the command that computes that commit and a check that the split repo's `main` already contains it.
3. **The spec freeze had no procedure in the record.** Step 1 now has one, and the rule for "two packages pass it" is decided (below).
4. **The core's 1.0.0 goldens do not exist** and `Cargo.toml` is at 0.0.0, so a tag now fails `xtask release plan`. Steps 2 and 3.
5. **The provider's `composer.json` carries a path repository** with a `1.0.0` alias. Packagist ignores `repositories` of a package it indexes, so it is harmless, but check that `composer require sussurrante/whisper-laravel` on a clean machine resolves the SDK from Packagist (step 11 does).

## 3. Decisions: what blocks v1 and what can wait

Read from the Resolution comments of [#38](https://github.com/sussurrante/whisper/issues/38), [#40](https://github.com/sussurrante/whisper/issues/40), [#42](https://github.com/sussurrante/whisper/issues/42), [#44](https://github.com/sussurrante/whisper/issues/44), [#46](https://github.com/sussurrante/whisper/issues/46) and [#47](https://github.com/sussurrante/whisper/issues/47). "Blocks" means the release cannot be correct without it. The maintainer decided nine of these on 2026-12-22 (the first table is theirs), with what each decision means. What is left in the other tables is open.

### Decided (2026-12-22, by the maintainer)

These were open in the Resolution comments; they no longer block anything, and none changes the 1.0.0 bytes except where it says so.

| Decision | Source | What was decided, and where it is recorded |
|---|---|---|
| **Output depends on the host's glibc** (7 of 21 cases differ on x86-64, 8 on arm64) | #38 (1) | A **weak v1 promise**: byte-identical within one target, one core version and one libm. The goldens are those of glibc 2.39. Providing our own libm is deferred to a later core minor with a drift report. [ADR 0005](adr/0005-v1-targets.md) (decision at the end), glossary _Target_, support matrix, operations guide. Nothing to build before the `Cargo.toml` bump. |
| **macOS forked child about 7× slower** | #38 (2) | **Accepted and documented** as the observation (about 7× slower on one macOS runner; `KMP_BLOCKTIME=0` removed it in #38's run; forking before first use expected to avoid it, not measured; Linux not measured). Any core change later is a minor with a drift report. [ADR 0004](adr/0004-openmp-on-in-native-core.md) (decision at the end), support matrix, operations guide, READMEs. |
| **`Whisper::adapter()`: public or `@internal`?** | #44 | **Public API**, documented in the PHP README and kept through 1.x. `php/AGENTS.md` (amendments to the #19 record). |
| **Test or drop the `illuminate/* ^13.0` floor** | #46 (2) | **Test it, and fix the floor**: the true floor is `^13.15` (laravel/ai 1.3.0 requires `illuminate/json-schema ^13.15`, so 13.0 to 13.14 cannot resolve with `laravel/ai ^1.3`), and `laravel/composer.json` now says `^12.77\|^13.15`. The `lowest-13` leg of `.github/workflows/laravel.yml` tests 13.46.0 (the lowest Composer installs under its default advisory blocking, with laravel/ai 1.3.0 and Testbench 11.0.0); 13.15 to 13.45 are untested. `governance/check.py` keeps the leg. |
| **The spec-freeze rule: what "two packages pass it" means for v1** | #12 Q11 | **The PHP SDK and the core CLI comparator** (`conformance core` and `conformance cli`). Rust and Go do not block v1. Step 1 below. The release report (gap 1) is still open. |
| **The `language` collision** (`WhisperTranscriptionResponse` vs a future `?string $language` on laravel/ai's response) | #51 draft, #15 Q15 | **Fixed before the first release** (a change in this tree, not a decision about the release): `$response->language` works whatever the parent declares. [`upstream.md`](upstream.md) row and the draft. |
| **The `laravel/ai` timeout: which shape to propose** | #51 draft | **Shape A** (nullable at the builder). The draft says so; the maintainer still posts it. |
| **The `whisper:doctor` warning for a Timeout that is short for the model** | #47 (1) | **An info line until #48's figures are published, then a warning in a minor.** Not built here. |
| **The benchmark's idle threshold** | #48 | **Stays at 0.5.** |

### Blocks v1

| Decision | Source | Why it blocks |
|---|---|---|
| **Import the tag ruleset and check its bypass list** (`actor_id: 5` unconfirmed) | #40 (1), `governance/README.md` | `release.yml` is already on `main`: until the ruleset is in force anyone with write access could push `core-v*`. |
| **Create the `release` environment with yourself as required reviewer** | #40 (2) | Without it `publish` runs unattended. |
| **Governance repos, split repos, `SPLIT_PUSH_TOKEN`** | #50 | There is nothing to register on Packagist without them. |
| **The release report** (gap 1) | #12 Q11, this page | Part of #53's scope. |

### Can wait (does not change the 1.0.0 bytes or the public API)

| Decision | Source | Note |
|---|---|---|
| macOS CPU check never run on a Mac below the baseline (none exists; the refusal path is covered through `SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES`) | #38 open | Accept; say so in the support matrix. |
| Stray 2 MB shellcheck wheel still served by its old SHA; 18 permanent Sigstore entries from dry runs | #40 (3), (4) | Informational. Dry-run attestation is opt-in now. |
| `setpgid(0,0)` in the CLI so the timeout can kill a group | #44 | A later core. |
| Without ext-ffi the glibc floor is not checked up front (an old glibc fails at the CLI's exec, mapped to `platform_unsupported`, never run on a real old glibc); the prompt and options are CLI arguments visible in `ps` unless `/proc` uses `hidepid`; the process adapter has CI only on the platforms of #45 | #44 open | Both are documented in the support matrix; accept for v1, or tell users of sensitive prompts to use the FFI adapter. |
| Child environment scrubbing list, `OMP_*`/`KMP_*` pass-through | #44 | Documented in the support matrix; confirm or change in a minor. |
| Decisions taken for you in #42, all to confirm: the pin cannot be replaced from the environment in production (`SUSSURRANTE_WHISPER_CORE_PIN` removed; tests use an in-process hook and `SUSSURRANTE_WHISPER_TEST_PIN` for a file under the temp directory); an unreadable `/proc/cpuinfo` leaves the CPU check to the core; `vendor/bin/sussurrante-whisper install` installs the core only, `--model` is opt-in; the case schema gained `cache_before.core`, `cache_after: "pinned"` and three placeholders; the HTTP code moved to `Net\Http` and the `HF_TOKEN` hint shows only for a model download that returns 401 or 403; three new upstream rows | #42 | None changes 1.0.0 bytes. Overturning the pin decision would weaken the hash defence. |
| Side-effect-free `environment()` | #42 | Not built; additive. |
| Model-management categories do not fail over; `core_dir` and `hf_token` read the SDK's environment | #46 (3), (4) | Recorded in ADR 0009; confirm. |
| `CoreState::Unpinned` is a doctor failure; probe memory; a public accessor for the default model id | #47 (2)–(5) | Confirm; the accessor is additive. |
| `since`/spec-version handling for a package pinned to a sealed core | #40 open, #33 | Matters at the first spec minor. |
| The real `publish` job and the "tag is on `main`" check have never run | #40 open | The first real tag is their first run: watch the Actions run, keep the reviewer approval for last. |
| Three known flaky tests (fake-ffmpeg race, #37 thread sample, PHP `.part`) | #40 open | Re-run only the failed job; a hardening task. |

### Decided (2026-12-24, by the maintainer)

- **The release report (gap 1):** the interim route. The maintainer uploads each target's conformance output from the release run to `core-v1.0.0` as text files, and the notes say it is not machine-readable.
- **#48/#49 (benchmark figures on arm64 and macOS), #51 (upstream reports), #52 (Herd):** v1 is released without them; none changes a byte of the core. The notes say so.
- **Tags and Packagist:** the maintainer runs steps 6 and 9 to 11; agents prepare the commands and do not tag (hard rule 6).

Notes for the `core-v1.0.0` Release:

> Spec 1.0 and the first Native core. Targets: Linux x86-64, Linux arm64, macOS arm64. Conformance output per target is attached as text; it is not a machine-readable report. Not done in this release: benchmark figures for Linux arm64 and macOS arm64, the Laravel Herd check (the support matrix says Unverified), and the upstream reports, which do not change the core.

## 4. The sequence

Every command is from [`releasing.md`](releasing.md) or `cargo xtask`. Boxes are yours to tick.

### Before anything is tagged

- [ ] **Step 0: setup that is already late.** The ruleset, the `release` environment, `sussurrante/.github`, `sussurrante/whisper-php`, `sussurrante/whisper-laravel`, `SPLIT_PUSH_TOKEN`, a Split run ([`governance/README.md`](../governance/README.md) is the checklist). `release readiness` shows `ruleset-imported`, `environment-release`, `repo-*` and `secret-split-push-token` as `pass`.
- [ ] **Step 1: freeze spec 1.0** (the rule below is the maintainer's decision of 2026-12-22).
  1. The ADR 0010 re-checks the freeze waits for are done: beam 5 memory flat over 200 jobs and FFI, CLI and library output identical ([#37](https://github.com/sussurrante/whisper/issues/37), measured on `base`, [`measurements/37`](measurements/37/README.md)); the two adapters agree on every case (#44, `adapters_agree.php`).
  2. "Two packages pass it" means **the PHP SDK** (`cargo xtask conformance php`, both adapters, plus `adapters_agree.php`) **and the core CLI comparator** (`cargo xtask conformance core` and `conformance cli`) pass every case of the freeze commit; Rust and Go packages do not block v1 (the Rust crate is built and its release is checked apart, [`release-rust.md`](release-rust.md)). Decide gap 1 (the release report) too.
  3. `cargo xtask spec check`, `cargo xtask conformance fixtures --check`, `cargo xtask registry check`.
  4. One commit on `main` that changes the wording of `spec/README.md` from "filling in" to "1.0, frozen: a fix to the prose, schemas or cases is a patch; new cases, options and Diagnostics keys are a minor; changing or removing one is a major" (#12 Q5), and edits nothing else in `spec/`. The commit core is tagged from is the freeze. No tag is made for the spec.
- [ ] **Step 2: set the core version** (the glibc/libm question is decided: the weak v1 promise, ADR 0005). Set `version = "1.0.0"` in the root `Cargo.toml` and let `cargo build` update `Cargo.lock` (CI uses `--locked`).
- [ ] **Step 3: bless the 1.0.0 goldens.** Push the branch. CI's `native-core` job blesses the missing `spec/conformance/goldens/1.0.0/<target>/`, fails on purpose and uploads `goldens-<target>`; commit those artefacts untouched, with the run URL in the message. Remove the unreleased `0.0.0` directory in the same branch (nothing pins it). `cargo xtask release check-patch` then says there is nothing to reproduce (no earlier sealed core, so no drift report).
- [ ] **Step 4: dry run.** Push a commit whose message contains `[release-dry-run]` to a `build/**` branch. It does not attest unless you write `[release-dry-run attest]` (a permanent public log entry). Read its artefacts: archives for three targets, conformance on them, scratch seals, `core-pin.json`.
- [ ] **Step 5: land it.** Fast-forward `main`. `release readiness`: `core-version` pass, `goldens` pass, `ci-main` pass, no `FAIL`.

### The release

- [ ] **Step 6: tag the core**, from `main`: `git tag core-v1.0.0 && git push origin core-v1.0.0`. Approve `publish` in the `release` environment when its run asks. Check the Release has the six archives, `SHA256SUMS`, `core-pin.json` and `sealed-goldens-1.0.0.tar.gz`, and the release report (gap 1). Verify an archive: `gh attestation verify <archive> --repo sussurrante/whisper --source-ref refs/tags/core-v1.0.0`.
- [ ] **Step 7: seal.** Download `sealed-goldens-1.0.0.tar.gz`, unpack it, run `cargo xtask release apply-seal --bundle <dir>`, commit the result. CI's `release-rules` job (`check-seals`) must pass.
- [ ] **Step 8: the PHP pin file** ([Committing the pin file](releasing.md#committing-the-pin-file)).
  1. `gh release download core-v1.0.0 --pattern 'core-pin.json' --dir <dir>`, then `gh attestation verify <dir>/core-pin.json --repo sussurrante/whisper --source-ref refs/tags/core-v1.0.0`.
  2. Copy it, untouched, to `php/resources/core-pin.json`. Never edit it.
  3. `gh release download core-v1.0.0 --pattern '*.tar.gz' --dir <archives>`, then `cargo xtask release pin-file --check --dir <archives> --version 1.0.0 --tag core-v1.0.0 --goldens-root spec/conformance/goldens --out php/resources/core-pin.json`. It must say it matches.
  4. Merge it to `main` (steps 7 and 8 can be one branch). The SDK's CI can install the real core only now. Wait for the Split run to push `php/` to `whisper-php` and `laravel/` to `whisper-laravel`.
- [ ] **Step 9: tag the SDK**, on the `main` commit that holds the pin file: `git tag php-v1.0.0 && git push origin php-v1.0.0`. The split repo gets the plain tag on the commit the split made of that same tree:
  ```
  sha=$(git subtree split --prefix=php php-v1.0.0)
  git fetch https://github.com/sussurrante/whisper-php.git main
  git merge-base --is-ancestor "$sha" FETCH_HEAD && echo "on main"   # must say "on main"
  git push https://github.com/sussurrante/whisper-php.git "$sha:refs/tags/v1.0.0"
  ```
  If it does not say "on main", stop: the Split run has not caught up (pushing anyway would carry the objects and land the tag off `main`). `--is-ancestor` needs `$sha` and `FETCH_HEAD` in the same full clone (not a shallow one), as `split.yml` uses. The `php-v*` tag does not start `release.yml`: it triggers on `core-v*` only.
- [ ] **Step 10: Packagist, the SDK first.** Submit `https://github.com/sussurrante/whisper-php`; the package name is the `composer.json` `name`, `sussurrante/whisper`, which claims the `sussurrante` vendor. Enable the GitHub auto-update hook. Check `composer show -a sussurrante/whisper` lists 1.0.0.
- [ ] **Step 11: the provider.** `git tag laravel-v1.0.0 && git push origin laravel-v1.0.0`, then the same split-tag recipe (with its ancestry check) with `--prefix=laravel` into `whisper-laravel`; submit `https://github.com/sussurrante/whisper-laravel` (`sussurrante/whisper-laravel`). Only after step 10: it requires `sussurrante/whisper ^1.0`.
- [ ] **Step 12: attach the release reports** per gap 1.
- [ ] **Step 13: the new packages, in their own time.** The Rust crates, the Go module and the two providers do not block the steps above and need none of them to be done first except what [`release-packages.md`](release-packages.md) names (the Go module needs step 8's pin file; the Rust crates need `core-v1.0.0` and the sys crate's download route). That page holds the names to claim, the Trusted Publishing setup, the prerequisites and the ordered checklist; `governance/split-packages-wizard.sh` walks the repositories, the token and the first split.

### Proving #53's done-when

#53's box is: on stock Linux and macOS, a fresh Laravel app runs `composer require`, `php artisan whisper:install`, `Transcription::fromStorage('x.mp3')->generate(provider: 'whisper')`. It can only be proved after a real release, so **it stays unticked and #53 stays open** until you have done this:

- [ ] On a stock Linux x86-64 or arm64 and on a macOS arm64 machine, a fresh `composer create-project laravel/laravel`, then `composer require sussurrante/whisper-laravel`, `php artisan whisper:install`, `php artisan whisper:doctor`, and the `Transcription` call with a real `x.mp3`. No path repositories, no mirror, no `SUSSURRANTE_WHISPER_TEST_PIN`.

The same flow is already proved against a scratch release by the `success-bar` job of [`.github/workflows/laravel.yml`](../.github/workflows/laravel.yml) (named "success bar (<target>, <adapter> adapter)"), which runs [`.github/scripts/laravel-success-bar.sh`](../.github/scripts/laravel-success-bar.sh) on a fresh Laravel app on Linux x86-64, Linux arm64 and macOS arm64, through the FFI and the process adapter (6 legs). It uses `cargo xtask release dev-release` (a scratch core, never published), the fake mirror and the test pin hook, and path repositories for the two packages. What it cannot prove: the real GitHub Release download, the committed pin file, the attestation, Packagist resolution, and a stock machine instead of a CI image.
