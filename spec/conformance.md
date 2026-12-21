# Conformance formats (spec 1.0)

RFC 2119 key words apply. The schemas in [`schemas/`](schemas/) are normative; this file explains them. Background: [ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md).

## Conformance case

[`case.schema.json`](schemas/case.schema.json). One file per case at `spec/conformance/cases/<group>/<id>.json`; the groups are `engine`, `decoding`, `output`, `errors`, `models` and `core-install`. A case is declarative data and holds an input, pinned transcription options and exactly one expected outcome:

- `{"golden": true}`: the Transcript equals the Golden for the target and Native core version;
- `{"error": "<category>"}`: the envelope is a failure with that category (the message is never asserted);
- `{"like": "<case id>", "class": "<tolerance class>"}`: the Transcript is like that case's Transcript under the class.

For a transcribe case (the default `op`) the model is always a registry ID, `threads` is always pinned and `expect` is required. When `expect` is an error, `options` and `run` are only required to be objects, so a case can pass `threads: 0`, `language: "english"` or `timeout_ms: 0` and expect `invalid_options`; for a golden or `like` outcome they are validated strictly. A case with `input.kind: samples` MUST list `surface:samples` in `requires`.

`requires` holds environment tags (`external_decoder`, `no_external_decoder`, `adapter:process`, `adapter:ffi`, `network:mirror`) and optional surfaces (`surface:samples`, `surface:abort`, `surface:core_install`). A case whose environment tag is unmet is a reported skip; one whose surface the package doesn't declare is "not applicable", which is a different outcome. An unmet `adapter:*` tag is an `environment` skip (the PHP driver runs one adapter at a time, `--adapter ffi|process`); `not_applicable` is only for surfaces, so a case that suits one adapter is tagged `adapter:<name>` and reported `environment` under the other. No case carries an adapter tag yet: every case runs under both PHP adapters with the same result (`php/tests/conformance/adapters_agree.php` checks it), and `core_crashed` and `adapter_unavailable` are package-tested.

## Model management and core install

A case with another `op` (`download`, `list`, `verify`, `prune`, `core_install`; the core-install group is described [below](#core-install-cases)) asserts an error category (`expect.error`), an explicit `{"ok": true}` (a `list` may add `includes`), the cache layout (`cache_after`) or the mirror's requests (`requests`), never a golden or a `like`. `download` and `verify` need `options.model`. `mirror` sets faults on the fake mirror, `cache_before` prepares the cache and `env` sets the SDK's configuration variables. Every model-management case requires `network:mirror`: the files it stages and downloads come from the fake mirror, and a driver with no mirror (the core reference driver, which has no model management) reports an `environment` skip.

`cache_after` is a map from a path relative to the cache root to the file's size in bytes, or `null` when the file must be absent. Paths follow [ADR 0003](../docs/adr/0003-embedded-registry-content-pinned-cache.md): a verified model is `models/<id>/<sha256>.bin`, a download in progress is `models/<id>/<sha256>.bin.part` beside it. `{sha256}` in a path stands for the registry hash of the case's `options.model`, so a case survives a regenerated registry (only where the case has an `options.model`). `cache_before` means: `part_bytes: N` a `.part` holding the first N bytes of the real file (so a resume ends with the right hash); `present: true` the complete real file at its final name; `corrupt_present: true` the same with its first byte flipped (right size, wrong content: only a re-hash notices); `stale_sha: true` a file `models/<id>/<64 zeros>.bin`, an entry under a hash the registry no longer lists; `root_is_file: true` the cache root replaced by a regular file.

`env` is a map of the variables the driver sets for the op: `HF_HUB_OFFLINE` (`"1"`) and `HF_TOKEN`. The driver clears both otherwise, and sets `HF_ENDPOINT` to the mirror's `/case/<id>` URL. `requests` lists the requests the mirror must have logged for the case, in order and no others, as `{range, status}` (`range` the Range header or `null`; `auth` optional): a resume is `bytes=N-` answered 206, a restart is `null` or a ranged 200, an offline or already-present model makes none (`[]`). `includes` (a `list` result only) names `{id, state}` entries that must appear in `result.models`.

Who judges what: a driver only reports the envelope. The tooling that runs the driver also runs the mirror and prepares one cache root per case (`<roots>/<case id>`, from `cache_before` with `conformance::mirror::cache::prepare`), and hands the comparator the evidence (`--registry`, `--cache-roots`, `--mirror-log`; `conformance::judge::Evidence`). A case that asks for `cache_after` or `requests` is a failure when the judge has none. A driver MUST use `<roots>/<case id>` as the cache root of an op case and `<mirror>/case/<case id>` as the endpoint.

### Core-install cases

The `core-install` group (`spec/conformance/cases/core-install/`, [#42](https://github.com/sussurrante/whisper/issues/42)) holds the cases of the `core_install` optional surface. Every one requires `network:mirror` (listed first, so the core reference driver reports its `environment` skip before it meets a surface it cannot run) and `surface:core_install`; a package that doesn't declare the surface reports `not_applicable`.

The core has not been released when a package is judged, so the tooling makes its own release of the core it built: it packs the cdylib and the CLI as the target's shared archive, generates the pin file from that archive with the release tooling (`conformance_release`, the same `package` and `pin_json` the release workflow runs), serves the archive from the fake mirror's `--core-dir` and gives the driver the pin (`--core-pin`; a package has no production override of its pin). The driver runs a core-install case in its own cache root with `SUSSURRANTE_WHISPER_MIRROR` at `<mirror>/case/<case id>` and no `SUSSURRANTE_WHISPER_CORE_DIR`.

- `op: core_install` runs the package's install (`$whisper->core()->install()`): `install_fresh` (the pinned files land at `core/<version>/<target>/`, one request), `install_present_makes_no_request` (an install that verifies makes none), `install_replaces_tampered_library`, and the failures `install_corrupt_download` (`core_verification_failed`: a byte of the archive flipped), `install_not_found` and `install_interrupted` (`download_failed`), each leaving nothing under the final name.
- A default (`transcribe`) op case with `cache_before.core` loads the core from that cache root: `load_not_installed` (`core_not_installed`) and `load_tampered_library` (`core_verification_failed`: right size, wrong SHA-256, so only a re-hash notices). Both assert `requests: []`: a transcription never fetches. They also stage the `base` model (`cache_before.present`), because the package resolves the model before it touches the core.
- `cache_before.core` is `installed` (the pinned files at `core/<version>/<target>/`, the CLI executable) or `tampered_library` (the same, the library's first byte flipped). In `cache_after`, a path may use `{core_version}`, `{target}` and `{library}` (the cdylib's file name), and the value `"pinned"` means the file exists and its SHA-256 is the one the pin lists for that name (`null` and sizes work as before).
- A default op case may also assert `requests` and `cache_after`; they are judged beside the expected error.

`core_version_mismatch`, `platform_unsupported` and `cpu_unsupported` are package-tested ([`errors.json`](errors.json)): they need a core that reports another version, or a host the suite cannot fake; the PHP SDK tests them with cpuinfo fixtures, `SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES` and a pin that names another version.

### The fake mirror

`cargo xtask mirror` (also the standalone `mirror` binary CI builds once per run) serves, with no hook in any package:

- `GET|HEAD /{owner}/{name}/resolve/{revision}/{file}`: the registry's files, read from the model cache. This is Hugging Face's URL, reached through `HF_ENDPOINT`. A triple the registry doesn't list, or a listed file that isn't in the cache, is 404.
- `GET|HEAD /{owner}/{name}/releases/download/{tag}/{asset}`: core release assets from `--core-dir`, as `<core-dir>/<tag>/<asset>`. This is GitHub Releases' URL, reached through `SUSSURRANTE_WHISPER_MIRROR`, which stands in for `https://github.com`. The tag is `core-v<version>` ([#40](https://github.com/sussurrante/whisper/issues/40), confirmed by [#42](https://github.com/sussurrante/whisper/issues/42): the install builds the URL from the pin file); the mirror treats it as opaque.
- Both answer `Range: bytes=N-` and `bytes=N-M` with 206 and `Content-Range`, and 416 past the end. Only those two forms are supported (no suffix ranges, no multiple ranges); a package's resume must use one of them. Files are streamed from disk, never read whole.

**A package MUST treat `HF_ENDPOINT` and `SUSSURRANTE_WHISPER_MIRROR` as base URLs that may carry a path** and append its routes to it. A case selects its faults by running with the base URL `http://127.0.0.1:<port>/case/<case id>`; the mirror reads that case's `mirror` block from the case files. An unknown case id is 404, so a typo can't pass as a fault-free run. Without the prefix no fault applies. Faults are deterministic and use absolute file offsets:

| Fault | Effect |
|---|---|
| `status_404` | the file's GET and HEAD answer 404 |
| `ignore_range` | a ranged request gets 200 and the whole file |
| `truncate_after: N` (N ≥ 1) | the reply promises its full length, then the connection closes once file offset N has been sent; a request starting at or after N is served whole, so a resume succeeds |
| `corrupt_byte: N` | the byte at offset N is XORed with `0xff` in every reply that covers it |
| `slow` | the body goes out in `--slow-chunk` pieces (default 16 KiB) `--slow-delay-ms` apart (default 50 ms) |

`GET /_log` returns the request log as JSONL (`/_log/<case id>` for one case): `{seq, case, method, path, range, auth, status, sent, note}`, so a case can assert fetch counts and ranged resumes. An entry is written once the response head is out; `sent` is the body bytes actually written, and `note` is `client_closed` when the client went away mid-body. `auth` says whether an `Authorization` header was present (for the token-origin assertion). Idle connections are closed after 10 s, a client that stops reading after 30 s, and more than 64 concurrent connections get 503. `--log FILE` appends the same lines to a file. `--fake DIR` writes and serves a small fake tree (a registry-shaped manifest, a few KiB of deterministic bytes per model, one fake core release) for tests that must not use real models; its hashes are its own, so a package's embedded registry rejects its files, which is how a tampered file is tested without a fault.

## Tolerance classes

`exact` (parsed JSON values equal), `same-words`, and `wer:<x>`; the comparator implements them ([#12](https://github.com/sussurrante/whisper/issues/12) Q12). Within one target and Native core version comparison is exact; the other classes apply only to external-decoder inputs, drift reports and a new target's sanity diff.

## Conformance manifest

[`manifest.schema.json`](schemas/manifest.schema.json). A package declares its name, the spec version it implements, the adapters it has, and which of the three **optional surfaces** it exposes: `samples`, `abort`, `core_install`. Everything else is mandatory.

## Driver output

[`driver-output.schema.json`](schemas/driver-output.schema.json). A **conformance driver** writes one JSON object per line (JSONL) per case: `{"case", "package", "adapter", "envelope"}`, where `envelope` is the [envelope](wire-format.md#envelope) it got from the package's public API. It never judges the outcome. `package` is `core` for the core reference driver, which has no conformance manifest: it exposes every optional surface and runs every case.

A driver also reports the cases it didn't run, as `{"case", "package", "adapter", "skipped": "environment" | "not_applicable", "reason"}` with no envelope: `environment` for an unmet environment tag, `not_applicable` for an optional surface the package doesn't declare. The two are different outcomes ([#12](https://github.com/sussurrante/whisper/issues/12) Q5, Q7).

## Fixtures

`input.fixture` names a file in [`conformance/fixtures/`](conformance/fixtures/), looked up there first and then in the fetched cache (`~/.cache/sussurrante-whisper/fixtures/`), for fixtures whose licence doesn't allow committing them. [`FIXTURES.md`](conformance/fixtures/FIXTURES.md) lists every fixture with its provenance; `cargo xtask spec check` fails on an unlisted one. Fixtures that can be generated deterministically are committed and reproducible with `cargo xtask conformance fixtures`.

## Cases of the run outcomes

[#12](https://github.com/sussurrante/whisper/issues/12) Q10 put `timeout_ms: 1` on `en_long_3m`. The `timeout` cases use `silence_5s.wav` instead, because that fixture is generated (so licence-clean and reproducible) and `en_long_3m` is neither committed nor fetched. It is just as deterministic: a 5 s clip is padded to the engine's 30 s window, so every run takes an encoder pass of milliseconds to seconds, always longer than 1 ms, and the Timeout has expired at the first poll after one. `timeout_1ms` leaves the language unset (the stop lands after pre-detection) and `timeout_1ms_lang_en` forces it (the stop lands inside the engine). A case may not rely on a transcription finishing within a few milliseconds.

`annotation_dropped_silence_lang_en` depends on the forced language: on `base`, silence with `language: en` makes the engine write a `[BLANK_AUDIO]` segment, which the annotation filter drops, while with the language unset the engine writes nothing and the filter has nothing to drop. The core test `the_engines_blank_audio_annotation_on_silence_is_dropped_and_counted` asserts `filtered_segments == 1` for it, so an engine bump that stops producing the annotation fails there and not silently here.

## Goldens

A **golden** is stored at `conformance/goldens/<core-version>/<target>/<case-id>.json`: the Transcript exactly as the Native core wrote it (its `result`, never the Diagnostics) plus one trailing newline. Beside them, `MANIFEST.json` records the core version, engine commit, target, the SHA-256 of every model and fixture the goldens were made from, and `released`.

- **Only the core reference driver writes goldens.** `cargo xtask conformance core --bless` runs it with `--bless`, which replaces the directory for the current core version and target, then judges the fresh output. Never edit a golden by hand; a golden that needs to change is regenerated, and a core patch must regenerate it byte for byte. `MANIFEST.json` records every golden's SHA-256, so `cargo xtask spec check` fails on a golden that no longer matches it (a hand edit), whether or not the version is released. It also checks the manifest against [`golden-manifest.schema.json`](schemas/golden-manifest.schema.json) and that every golden case has its golden in each unreleased directory.
- **Reproducible.** `cargo xtask conformance core --check` runs the driver, regenerates the goldens in memory and compares them byte for byte with the committed ones, writing nothing. It works on a sealed version too: a core patch must reproduce its sealed goldens exactly. The driver refuses a goldens directory whose `MANIFEST.json` is missing or invalid.
- **Immutable once released.** `cargo xtask conformance core --seal` sets `released: true` in the manifest, and from then on `--bless` and `--seal` refuse that directory. `cargo xtask conformance sealed` (a CI job) fails if any file of a directory sealed on the merge-base with `origin/main` differs from it. The release workflow seals a scratch copy on each target's runner and publishes the sealed manifests; `cargo xtask release apply-seal` commits them after the release, and `cargo xtask release check-seals` fails if a directory is sealed without its `core-v<version>` tag ([`docs/releasing.md`](../docs/releasing.md)).
- A new target's goldens are blessed on that target's runner into their own `<target>` directory. In CI the target's `native-core` job does it when the directory is missing: `--bless` writes it, the job uploads it as the `goldens-<target>` artifact and fails on purpose, and the artifact is committed untouched with the run's URL in the commit message (#38). The files are never copied from another target. Where the new target's output differs from another target's, that is reported (see the sanity diff below), not smoothed over.

**Conformance drivers scrub the host's OpenMP thread caps.** `OMP_THREAD_LIMIT`, `KMP_ALL_THREADS`, `KMP_DEVICE_THREAD_LIMIT` and `OMP_MAX_ACTIVE_LEVELS` change the team the engine gets, and so its output; a case states its own `threads`. The core reference driver and the PHP driver remove them from their environment before the core's runtime starts, and `cargo xtask conformance` removes them from the processes it spawns, so a host that exports a cap still gets the goldens.

## The comparator and the reference driver

Besides the reference driver, the release workflow runs the shipped CLI itself through `cli_driver` (package `cli`, adapter `process`: file and buffer cases; samples, abort and core install are `not_applicable`) with `cargo xtask conformance cli --cli <binary>`, and the shipped cdylib through the PHP driver with `cargo xtask conformance php --core-dir <dir>`; each is judged against the goldens of the core version and target the CLI's `info` reports.

The comparator is the `comparator` binary of the `sussurrante-whisper-conformance` crate (no engine dependency), also linked into `cargo xtask`: `comparator --package <package> --cases <dir> --goldens <dir> --driver <file.jsonl>`. It prints one verdict per case and exits non-zero if any fails.

- A golden is compared with `exact`: parsed JSON values, object key order, string bytes, numbers as f64 (`1e-5` equals `1.0e-5`). Because numbers are compared as f64, integers above 2^53 that parse to the same f64 compare equal, and `-0` equals `0`; no Transcript field comes near 2^53, and the specification never relies on the sign of zero. Diagnostics are never compared. The Transcript invariants (`0 <= start_ms <= end_ms <= duration_ms`, segments ordered by start) are checked on every success.
- For an error case only the category is compared. A case with no line, two lines, or a line [`driver-output.schema.json`](schemas/driver-output.schema.json) (and through it the envelope, Transcript and Diagnostics schemas) doesn't allow fails, and so does a duplicate object key; an unparseable line is reported as `not JSON`, as does a line for a case that doesn't exist.
- `same-words` and `wer:<x>` are accepted only on a `like` case that requires `external_decoder` ([ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md)). Every other outcome is exact. The drift report and the new-target sanity diff use the same implementation (`conformance::tolerance`).
- A skip is accepted only when the case allows it: `environment` when the case requires an environment tag, `not_applicable` when it requires an optional surface and the package isn't `core`.

The core reference driver (`reference_driver`, crate `sussurrante-whisper-reference-driver`) runs the cases through the core library crate (the library adapter), maps `options.model` from the registry to the model cache, and writes the JSONL. It passes a case's `run` object to the core and exposes the abort hook: a case that requires `surface:abort` runs with a hook that answers true at its first poll ([run outcomes](wire-format.md#run-outcomes)). A case it can't run (an op other than `transcribe` that doesn't require `network:mirror`, the core install surface) stops it with an error rather than a skip, so no case passes unrun; the model-management cases require `network:mirror`, so it reports them as `environment` skips (the Native core has no model management). At the moment it runs the 16 kHz mono WAV file cases of the `engine`, `decoding` and `errors` groups.

For `external_decoder` and `no_external_decoder` the core driver controls the environment: a case that requires `external_decoder` is a reported `environment` skip where no ffmpeg is installed (CI installs it), and one that requires `no_external_decoder` runs with `external_decoder: false`, which makes the tag true by construction whatever is installed. A package driver MUST do the same, or its `no_external_decoder` cases fail on any machine that has ffmpeg.

### Samples cases

A samples case (`input.kind: samples`, `requires: surface:samples`) names a 16 kHz mono signed 16-bit PCM WAV fixture. The driver reads the WAV, takes the data chunk (walking past any other chunk, padding included) and hands the core each little-endian sample `s` as the `f32` `s / 32768.0`: the exact value the core's own WAV decoder produces. It expects `like: <the WAV's file case>, class: exact`, so the samples surface and the file path agree byte for byte. `conformance::samples::from_wav` is the reference implementation.

The CI artifact `mirror` is a Linux x86-64 binary. A package job on another target builds the mirror itself (`cargo build --release -p sussurrante-whisper-conformance --bin mirror`). The PHP matrix (`.github/workflows/php.yml`, #45) does that once per target and runs the PHP tests and conformance, both adapters, on Linux x86-64 (PHP 8.3 to 8.6, ffmpeg present and absent) and the newest PHP on Linux arm64 and macOS arm64. The `mirror-consumer` job runs on Linux x86-64 only. `--models` and the package's cache root are different directories even though both contain `models/`: `cargo xtask core fetch` writes flat `models/<file>`, a package's cache holds `models/<id>/<sha256>.bin`; never point one at the other.
