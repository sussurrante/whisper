# Releasing the Native core

How a Native core version is released (ADR 0006, #40). The maintainer does steps 1, 3 and 5 to 7; CI does the rest. Nothing here is run by an agent: no tag, no Release, no registry (hard rule 6).

1. **Decide the version.** A patch (same bytes) , a minor (an engine bump, any change to output bytes, a new option) or a major (a C ABI break). Set `version` in the root `Cargo.toml`.
2. **Bless the goldens** for that version on each target: CI's `native-core` job blesses a missing directory, fails on purpose and uploads `goldens-<target>`; commit those artefacts untouched (#38). Goldens for a version stay unsealed until the release.
3. **A patch or a minor over a sealed core:** `cargo xtask release check-patch` (CI runs it on every push) holds a patch to the previous sealed core's goldens, byte for byte, over the previous core's cases. For a minor or a major, generate the drift report, read it, and sign it off:
   `cargo xtask release drift --previous <old> --new <new> --out docs/drift/<old>-to-<new>.md`, then replace `Signed off: (pending)` with `Signed off: <you> <date>`. The release workflow refuses a minor without it. With no earlier sealed core (the first release) there is nothing to hold it to.
4. **Dry run** (any time, nothing is published): push a commit whose message contains `[release-dry-run]` to a `build/**` branch, or, once `release.yml` is on `main`, run the workflow by hand with the tag name `core-v<version>-dryrun`. It builds both archives for the three targets, runs conformance on them, seals scratch copies, writes the pin file, attests the archives and verifies the attestations with `gh attestation verify`, then rehearses the publish step with a read-only token. Everything is kept as workflow artefacts. The attestations of a dry run are public (see below).
5. **Tag:** `git tag core-v<version> && git push origin core-v<version>`, from `main`. Only the maintainer can: the tag ruleset (`governance/rulesets/release-tags.json`) allows no one else. The workflow runs the same chain as the dry run, and only its last job, `publish`, creates the GitHub Release.
6. **After the release:**
   - download the `sealed-goldens-<version>.tar.gz` asset, unpack it and run `cargo xtask release apply-seal --bundle <dir>`; commit the result. It copies the sealed manifests only after checking that each differs from the committed one in `released` and nothing else. CI's `release-rules` job then verifies that a sealed version has its `core-v<version>` tag, all its targets sealed and its golden hashes intact; `sealed-goldens` keeps it immutable.
   - the PHP SDK's pin file is the release's `core-pin.json`, generated from the archives. Copy it to `php/resources/core-pin.json` for the SDK release (#42); never edit it.
7. **Only then** tag the SDKs (`php-v…`), whose pin file names this core.

## What the artefacts are

Per target (`linux-x86_64-v3`, `linux-arm64-v8.2`, `macos-arm64`), flat, reproducible tarballs:

- `sussurrante-whisper-core-<version>-<target>.tar.gz`, the **shared archive**: `libsussurrante_whisper.so|.dylib`, `sussurrante-whisper` (the CLI), `LICENSE`, `THIRD_PARTY_NOTICES`. Unpacked as it is into `<cache>/core/<version>/<target>/` (what `SUSSURRANTE_WHISPER_CORE_DIR` names).
- `sussurrante-whisper-core-<version>-<target>-static.tar.gz`, the **static archive**: `libwsp_engine.a` (the partially linked object), `LICENSE`, `THIRD_PARTY_NOTICES`.
- `SHA256SUMS`, `core-pin.json` ([schema](../spec/schemas/core-pin.schema.json)) and `sealed-goldens-<version>.tar.gz`.

`core-pin.json` holds, per target, each archive's asset name, SHA-256 and size, and the SHA-256 of every file inside it that a package verifies before each load or exec (the cdylib and the CLI), plus the digest of the target's goldens. An asset's URL is `<base>/<repository>/releases/download/<tag>/<asset>`, where `<base>` is `https://github.com` or `SUSSURRANTE_WHISPER_MIRROR`.

## Attestations

Each archive gets a build-provenance attestation. For a public repository GitHub records it in the **public** Sigstore transparency log, permanently: the entry names the repository, the workflow file, the ref and commit, and the archive's digest. A dry run therefore leaves a permanent public record of a throwaway build. It is also not distinguishable from a release's by the plain `gh attestation verify <archive> --repo sussurrante/whisper`, which accepts both. Only a verification that pins the ref tells them apart: `--source-ref refs/tags/core-v<version>` (what the release notes and the SDKs' install step must use) is refused for a dry run, whose ref is a branch or a `-dryrun` tag.
