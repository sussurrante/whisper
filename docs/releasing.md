# Releasing the Native core

How a Native core version is released (ADR 0006, #40). The maintainer does steps 1, 3 and 5 to 7; CI does the rest. Nothing here is run by an agent: no tag, no Release, no registry (hard rule 6). The whole first release (spec, core, SDKs, Packagist), in order and with its readiness table, is [`release-v1.md`](release-v1.md); `cargo xtask release readiness` checks what a machine can.

1. **Decide the version.** A patch (same bytes) , a minor (an engine bump, any change to output bytes, a new option) or a major (a C ABI break). Set `version` in the root `Cargo.toml`.
2. **Bless the goldens** for that version on each target: CI's `native-core` job blesses a missing directory, fails on purpose and uploads `goldens-<target>`; commit those artefacts untouched (#38). Goldens for a version stay unsealed until the release.
3. **A patch or a minor over a sealed core:** `cargo xtask release check-patch` (CI runs it on every push) holds a patch to the previous sealed core's goldens, byte for byte, over the previous core's cases. For a minor or a major, generate the drift report, read it, and sign it off:
   `cargo xtask release drift --previous <old> --new <new> --out docs/drift/<old>-to-<new>.md`, then replace `Signed off: (pending)` with `Signed off: <you> <date>`. The release workflow refuses a minor without it. With no earlier sealed core (the first release) there is nothing to hold it to.
4. **Dry run** (any time, nothing is published): push a commit whose message contains `[release-dry-run]` to a `build/**` branch, or, once `release.yml` is on `main`, run the workflow by hand with the tag name `core-v<version>-dryrun`. It builds both archives for the three targets, runs conformance on them, seals scratch copies, writes the pin file and rehearses the publish step with a read-only token. Everything is kept as workflow artefacts. **A dry run does not attest by default**, because an attestation is a permanent public record (see below); without it the checks that need one are skipped and say so, and the archives are still checked against `SHA256SUMS` and the pin file. To attest as well, put `[release-dry-run attest]` in the message (or tick `attest` in "Run workflow"); the attestations are then verified with `gh attestation verify`, pinned to the run's workflow, ref and commit. A real release always attests.
5. **Tag:** `git tag core-v<version> && git push origin core-v<version>`, from `main`. Only the maintainer can: the tag ruleset (`governance/rulesets/release-tags.json`) allows no one else. The workflow runs the same chain as the dry run (attesting), and only its last job, `publish`, creates the GitHub Release. That job uses the `release` environment, so it waits for the required reviewer's approval before it gets a write token.

**Before `release.yml` reaches `main`** the maintainer must (once): import the tag ruleset, and create the `release` environment (Settings, Environments, New environment, `release`) with themself as a required reviewer. The ruleset has to be in force first: until it is, anyone with write access could push a `core-v*` tag that starts the chain. The environment is what stops that chain, even then, before `publish`: without the environment the job would run unattended. Neither is created by the build.
6. **After the release:**
   - download the `sealed-goldens-<version>.tar.gz` asset, unpack it and run `cargo xtask release apply-seal --bundle <dir>`; commit the result. It copies the sealed manifests only after checking that each differs from the committed one in `released` and nothing else. CI's `release-rules` job then verifies that a sealed version has its `core-v<version>` tag, all its targets sealed and its golden hashes intact; `sealed-goldens` keeps it immutable.
   - the PHP SDK's pin file is the release's `core-pin.json`, generated from the archives. Copy it to `php/resources/core-pin.json` for the SDK release (#42); never edit it. The step-by-step is in [Committing the pin file](#committing-the-pin-file).
7. **Only then** tag the SDKs (`php-v…`), whose pin file names this core.

## What the artefacts are

Per target (`linux-x86_64-v3`, `linux-arm64-v8.2`, `macos-arm64`), flat tarballs with deterministic packaging (sorted entries, fixed owner and times; the engine bytes inside differ between builds, so two runs do not give identical archives):

- `sussurrante-whisper-core-<version>-<target>.tar.gz`, the **shared archive**: `libsussurrante_whisper.so|.dylib`, `sussurrante-whisper` (the CLI), `LICENSE`, `THIRD_PARTY_NOTICES`. Unpacked as it is into `<cache>/core/<version>/<target>/` (what `SUSSURRANTE_WHISPER_CORE_DIR` names).
- `sussurrante-whisper-core-<version>-<target>-static.tar.gz`, the **static archive**: `libwsp_engine.a` (the partially linked object), `LICENSE`, `THIRD_PARTY_NOTICES`.
- `SHA256SUMS`, `core-pin.json` ([schema](../spec/schemas/core-pin.schema.json)) and `sealed-goldens-<version>.tar.gz`.

`core-pin.json` holds, per target, each archive's asset name, SHA-256 and size, and the SHA-256 of every file inside it that a package verifies before each load or exec (the cdylib and the CLI), plus the digest of the target's goldens. An asset's URL is `<base>/<repository>/releases/download/<tag>/<asset>`, where `<base>` is `https://github.com` or `SUSSURRANTE_WHISPER_MIRROR`.

## Attestations

Each archive, `core-pin.json` and `SHA256SUMS` get a build-provenance attestation (the pin file and the sums so that a consumer who fetches them can check where they came from too). For a public repository GitHub records it in the **public** Sigstore transparency log, permanently: the entry names the repository, the workflow file, the ref and commit, and the archive's digest. A dry run that attests (only on request, see step 4) therefore leaves a permanent public record of a throwaway build. It is also not distinguishable from a release's by the plain `gh attestation verify <archive> --repo sussurrante/whisper`, which accepts both. Only a verification that pins the ref tells them apart: `--source-ref refs/tags/core-v<version>` (what the release notes and the SDKs' install step must use) is refused for a dry run, whose ref is a branch or a `-dryrun` tag. The workflow's own verification also pins `--source-digest` to the commit, so an attestation of the same bytes from an earlier run is not accepted for this one.

## Committing the pin file

The PHP SDK reads its pin from `php/resources/core-pin.json` (the SDK has no production override: the tests and the conformance driver replace it in process, and a test's subprocess may name a file under the temp directory). There is no committed copy before the first release: a development checkout has none, and the SDK says so (`internal`, naming the file) instead of installing anything. At the first real release (and at every core bump), after the `release` workflow has published and its checks have passed:

1. Download `core-pin.json` from the Release (or the workflow's artefact) and `gh attestation verify` it the way the release notes say (`--source-ref refs/tags/core-v<version>`). A pin of a dry run names a `-dryrun` tag and the SDK refuses it.
2. Copy it, untouched, to `php/resources/core-pin.json` in a branch and commit it. The pin file lists three targets; the SDK pins them all.
3. Get the Release's archives (`gh release download core-v<version> --pattern '*.tar.gz' --dir <dir>`) and check the pin against them: `cargo xtask release pin-file --check --dir <dir holding the Release's archives> --version <version> --tag core-v<version> --goldens-root spec/conformance/goldens --out php/resources/core-pin.json` (the workflow's own flags; the goldens digest does not depend on the seal). It must say it matches.
4. Only then tag the SDK (`php-v…`). The SDK's CI cannot install the real core until this file is there; until then its install tests use a synthetic release and its conformance run a release it makes of the core it built (`conformance_release`, never published).

Go reuses the same file ([ADR 0006](adr/0006-native-core-delivery.md)).
