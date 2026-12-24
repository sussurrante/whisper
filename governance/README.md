# Governance drafts (#50, #69)

Everything here is staged in the monorepo; nothing has been created or changed on GitHub. Check it with `python3 -I governance/check.py` (needs PyYAML); CI runs that plus actionlint and the docs check (`python3 -I governance/docs_check.py`, its tests `python3 governance/test_docs_check.py`: package READMEs carry no relative links, links resolve, operations figures equal the committed measurements, #49) (`.github/workflows/governance.yml`).

| Path | Goes to | Notes |
|---|---|---|
| `dot-github/` | root of the new `sussurrante/.github` repo | `SECURITY.md`, `CODE_OF_CONDUCT.md` (Contributor Covenant 3.0), `ISSUE_TEMPLATE/`, `PULL_REQUEST_TEMPLATE.md` |
| `split-repos/.github/workflows/close-prs.yml` | source of truth for the split repos' auto-close | already copied to `php/.github/workflows/` and `laravel/.github/workflows/`, so the split carries it (see below) |
| `../.github/workflows/split.yml` | stays in the monorepo | subtree split to the split repos; no-op until set up |
| `rulesets/release-tags.json` | the repo's tag ruleset (Settings, Rules, Rulesets, New tag ruleset, Import) | only the maintainer creates `core-v*`, `php-v*`, `laravel-v*` and `go/v*` tags (#40); `check.py` also asserts that only `release.yml`'s `publish` job can write |
| `split-repos/split-packages.yml` | `.github/workflows/split-packages.yml`, **once the repos exist** | the same split for `go/`, `laravel-go/` and `laravel-rust/` (#69); staged, not live (see "New packages") |
| `../.github/scripts/split-package.sh` | stays in the monorepo | the commit each new split repo gets (left-out directories, dropped `replace` and `path` lines); `governance/test_split_package.py` tests it |
| `split-packages-wizard.sh` | run by the maintainer | the new repos, the token's reach, the first split and its content, the auto-close, crates.io |
| `../.github/dependabot.yml` | stays in the monorepo | monthly, grouped; Symphonia and rubato get their own PRs; uses only existing labels (`core`, `php`, `laravel`) |

The org's default issue forms apply to a repo only if it has no `ISSUE_TEMPLATE/` of its own. The monorepo has none, so it picks these up once `sussurrante/.github` is public.

## Maintainer checklist

`governance/split-setup-wizard.sh` walks through the token, secret, first split, test PRs and settings checks of this list (it never writes the token to disk). The org, the three repos, the tag ruleset and the `release` environment were already created on 2026-12-22.

- [ ] Import `rulesets/release-tags.json` as a tag ruleset on the monorepo (not created through the API by the build): it blocks creating, updating and deleting the four tag families for everyone but the repository admin role. **Do this before `release.yml` reaches `main`.** Check it by trying to push `core-v0.0.0-ruleset-test` as a non-admin (it must be refused), and delete nothing. Two facts of the file were not confirmed in GitHub's documentation: `actor_id: 5` as the *Repository admin* role (the docs name no role ids), so after the import open the ruleset and check that its bypass list shows "Repository admin" and nobody else; and `non_fast_forward` (the REST name of "Block force pushes", which GitHub's rules page says applies to targeted branches *or tags*).
- [ ] Create the Actions environment `release` on the monorepo (Settings, Environments) with the maintainer as a required reviewer, also before `release.yml` reaches `main`: the `publish` job uses it, so a pushed `core-v*` tag still waits for an approval.
- [ ] Create `sussurrante/.github` (public) and copy the contents of `dot-github/` to its root.
- [x] Choose the code-of-conduct alias (a project address, never a personal one), make the mailbox work, and replace the `TODO(maintainer)` in `CODE_OF_CONDUCT.md` (done 2026-12-23: a forwarding alias; `governance/check.py` now requires a bold contact address and no placeholder).
- [ ] Create `sussurrante/whisper-php` and `sussurrante/whisper-laravel` (public, empty, no README).
- [ ] On both: disable Issues. Also turn Discussions off on the org and the monorepo.
- [ ] Create a fine-grained PAT (or a GitHub App token) limited to those two repos with Contents: read and write and Workflows: read and write (the split carries `.github/workflows/close-prs.yml`). Save it as the monorepo's Actions secret `SPLIT_PUSH_TOKEN`.
- [ ] Re-run the **Split** workflow (Actions, Run workflow) and check both split repos' `main`.
- [ ] Open a test PR on a split repo and check that `Close PRs` closes it with the pointer. Delete the branch afterwards.
- [ ] The auto-close message links `CONTRIBUTING.md` on `main`: it exists since #49, so the link resolves once that change is on `main`.
- [ ] Private vulnerability reporting is already on (2026-12-19); confirm the link in `SECURITY.md` resolves once the monorepo is public.

## Why the workflow is copied into `php/` and `laravel/`

The split repos mirror `php/` and `laravel/` exactly, and the split push is not forced. A workflow committed only on a split repo would make the next push non-fast-forward. So the workflow lives in the subtrees and the split ships it. `check.py` fails if a copy drifts from `split-repos/`.

## New packages: Go, Laravel Go and Laravel Rust (#69)

Drafted, nothing created. The names, the Trusted Publishing setup, the prerequisites and the ordered release checklist are in [`docs/release-packages.md`](../docs/release-packages.md); this section is the governance side.

- **Why the file is staged and not in `.github/workflows/`.** `SPLIT_PUSH_TOKEN` is set and reaches `whisper-php` and `whisper-laravel` only. A live matrix entry for a repo that does not exist would fail the run (the guard's `exit 1`, on purpose) on every `go/**` push. `check.py` checks the staged file with the invariants of `split.yml` and keeps a live copy identical.
- **The split is not a plain `git subtree split`.** `.github/scripts/split-package.sh` leaves `conformance-driver/` out of the Go split, drops the `replace github.com/sussurrante/whisper-go => ../go` line from `laravel-go/go.mod` and `path = "../rust"` from `laravel-rust/Cargo.toml`. It rewrites each commit from its own tree with its original author, committer, dates and message, so the result depends on history only, a commit that needs no change keeps its subtree-split id, and the push stays a fast-forward (no `--force`). `split-package.sh --release-check <prefix>` says whether a tree can be tagged (a Go pin file, a released `whisper-go` version, a versioned dependency).
- **`go/resources/core-pin.json` is not copied by the split.** It is committed under `go/resources/` at the release ([`docs/releasing.md`](../docs/releasing.md#committing-the-pin-file)) and the split carries it with every other file.
- **No split for the Rust language package.** Its crates depend on `core/` by path and crates.io does not read git; `docs/release-packages.md` says why and what the alternative costs.
- **A repo is called `whisper-<directory>`** (`close-prs.yml` takes the pointer's directory from the name); `check.py` fails otherwise.

Checklist (the maintainer's):

- [ ] Decide the repositories ([`release-packages.md`](../docs/release-packages.md), "Repository names"): `whisper-go` and `whisper-laravel-go` are fixed by the Go module paths; `whisper-laravel-rust` is a suggestion; no `whisper-rust`.
- [ ] Create them (public, empty, no README) and turn Issues off.
- [ ] Add them to `SPLIT_PUSH_TOKEN`'s repository access (Contents and Workflows: read and write), still not the monorepo.
- [ ] Copy `split-repos/split-packages.yml` to `.github/workflows/split-packages.yml` (an ordinary change, `check.py` keeps the two identical), then run `governance/split-packages-wizard.sh`.
- [ ] Re-check the content of each split repo before the first tag (the wizard does; the Go proxy keeps a version it has fetched).
