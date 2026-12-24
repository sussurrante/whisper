# Support matrix

**Status: spec 1.0, intended support.** The Native core builds on all three targets in CI, the PHP SDK and the Laravel PHP provider are built and run in CI as the tables below say, and Native core 1.0.0, `sussurrante/whisper` 1.0.0 and `sussurrante/whisper-laravel` 1.0.0 are released. This is what v1 commits to, consolidated from the decision record. The build effort keeps it current, and it becomes the published matrix when v1 ships. Rows marked *planned* describe a package that is not built yet. Package READMEs link here rather than repeating it.

Every row has one **support tier** (see [`CONTEXT.md`](../CONTEXT.md)):

- **Supported:** built and checked by CI on every release.
- **Unverified:** built and expected to work, but not checked by CI.
- **Unsupported:** not built, or known not to work.

## Targets

The Native core is built for three targets ([ADR 0005](adr/0005-v1-targets.md)). Results are byte-identical within a target **for a given libm**, and may differ across targets: the same Linux binary run on glibc 2.28 and on glibc 2.39 gives other language probabilities, and on arm64 in some fixtures other text (ADR 0005, decided: this weak promise is v1's; providing our own libm is deferred to a later core minor with a drift report). The committed goldens are those of glibc 2.39 (Ubuntu 24.04).

| Target | ISA baseline (explicit features) | OS floor | Tier |
|---|---|---|---|
| Linux x86-64 | x86-64-v3 label: AVX, AVX2, FMA, F16C, BMI2 | glibc ≥ 2.28 (built in `manylinux_2_28`) | Supported |
| Linux arm64 | `armv8.2-a+dotprod+fp16` | glibc ≥ 2.28 | Supported |
| macOS arm64 | Apple Silicon, CPU only | macOS 11.0 | Supported |

- **Linux distributions:** supported where CI runs: the Ubuntu runner, the official `php` images, and a smoke test of the bare CLI in `almalinux:8`. Other glibc ≥ 2.28 distributions are **unverified**.
- **macOS versions:** supported on the CI version (`macos-15`; `macos-14`, the ADR's first choice, is no longer offered to this repository's runners). Other versions from 11.0 up are **unverified**.
- **macOS and `fork`:** a forked child that uses the Native core completes with the parent's Transcript. A child forked after the parent had already run a transcription ran about 7× slower on one 3-core `macos-15` runner (#38's probe); `KMP_BLOCKTIME=0` for the whole process removed it in that run; forking before the first use of the Native core is expected to avoid it but is not measured. Slowness was observed on macOS only; Linux fork timing was not measured. Accepted for v1 ([ADR 0004](adr/0004-openmp-on-in-native-core.md)).
- **arm64 hosts:** Raspberry Pi 5, Graviton 2+, Ampere Altra/One, and Docker Desktop or Sail on Apple Silicon all meet the baseline.
- **Hosts with no matching target, and CPUs below the baseline,** get a typed error before loading: `platform_unsupported` or `cpu_unsupported`. They never get a loader failure or a SIGILL.
- **When `/proc/cpuinfo` cannot be read** (open_basedir, a sandbox) the PHP pre-check has nothing to go on and does not guess: the hashed Native core checks the CPU itself, in Rust, before any ggml call, and answers `cpu_unsupported` from `wsp_info` / the model load. There is no fallback to the process adapter.
- **Hash, then load (PHP, FFI).** On Linux the cdylib is hashed through an open file descriptor and `dlopen`ed as `/proc/self/fd/N`, so replacing it *by name* after the check (rename, new symlink) changes nothing. Writing into the same inode between the hash and the load, by someone who can already write to the cache directory, is not closed (the core is mapped after the check); where `/proc/self/fd` is absent (macOS) the plain path is loaded and a replacement in that window is possible. The cache directory is the trust boundary: keep it writable only by the user that runs PHP.

- **Hash, then exec (PHP, process adapter).** Every pinned file is hashed once per worker; each job compares device, inode, size, mtime and ctime and re-hashes on any change (a swapped CLI is `core_verification_failed`). On Linux the CLI is hashed through an open descriptor and exec'd as `/proc/self/fd/3`, so replacing it *by name* after the check runs the file that was hashed. Not closed: a write into the same inode in that window, and a change within one second that keeps all five values; macOS execs the path, so a replacement in that window is possible. Same trust boundary: the cache directory. Files written within two seconds of being hashed are not trusted by their stat identity and are hashed again at the next job (as git treats racy files). The child's environment drops names that look like secrets (`*TOKEN*`, `*SECRET*`, `*PASSWORD*`, `*API_KEY*`, `*_KEY`, `*CREDENTIAL*`, `HF_*`, `HUGGING_FACE_*`, `SUSSURRANTE_WHISPER_*` but the CPU-features hook); `LD_PRELOAD` and `LD_LIBRARY_PATH` are inherited and act on both adapters alike. The options (a prompt included) and the audio path are command-line arguments of the CLI, so `ps` and `/proc/<pid>/cmdline` show them to other local users unless `/proc` is mounted with `hidepid`; a host that cannot accept that uses the FFI adapter. One argument is limited to 120,000 bytes under the process adapter (`invalid_options`). A buffer input is written to a 0600 file in a fresh 0700 directory under the system temporary directory and removed after the job; a worker killed by SIGKILL mid-job leaves it behind.

## Unsupported platforms

Raspberry Pi 4/3, Graviton 1 and Cortex-A72/A53 boards; pre-AVX2 x86; VMs with a generic CPU model (set the CPU type to `host`); musl/Alpine; Windows; Intel Macs; GPU backends. Adding a lower baseline or a new platform is a later, additive effort (map: Out of scope).

## PHP SDK and Laravel PHP provider

| Component | Constraint | CI |
|---|---|---|
| PHP | `^8.3` | 8.3–8.6 on Linux x86-64; the newest on Linux arm64 and macOS arm64 |
| Laravel (`illuminate/*`) | `^12.77 \|\| ^13.15` | lowest (12.77), lowest 13 (13.46.0) and latest (13.48); 13.15 to 13.45 untested |
| `laravel/ai` | `^1.3` | lowest and latest |

### Environment and adapter

`adapter: auto` picks the FFI adapter where it's usable, and the process adapter otherwise. The **timeout** is hard under the process adapter and best effort under FFI: the worst case overshoots by one encoder pass. [`operations.md`](operations.md) gives the figures that were measured (two models, not all) and says which models have none.

| Environment | FFI adapter | Process adapter | Tier |
|---|---|---|---|
| CLI with ext-ffi (queue workers, Artisan): Ubuntu/Debian apt PHP, Sail, Homebrew | ✅ default under `auto` | ✅ | Supported (Ubuntu apt `php-cli`, Homebrew) |
| Official `php` Docker images (no ext-ffi) | ❌ | ✅ default | Supported (`php:8.x-cli`, `php:8.x-fpm`) |
| FPM / FrankenPHP, in-request | only with `ffi.enable=true` | ✅ default | Supported through the official FPM image |
| Octane (Swoole, RoadRunner) | ✅ if ext-ffi is loaded | ✅ | Unverified |
| Laravel Herd | presumably ✅ | ✅ | Unverified (not yet run on a Mac with Herd: [check](herd-check/README.md)) |
| `proc_open` disabled | as above | ❌ | Unsupported unless the FFI adapter is usable |

In-request use under FPM is meant for small models and short audio only. Queue workers are the primary place to run inference.

## Rust crate

| Component | Constraint | Tier |
|---|---|---|
| `sussurrante-whisper` (*nothing released*: file, buffer and samples input, the abort hook, models, errors and the `Transcriber` seam, all of spec 1.0 that Rust declares; [what is left to release](release-rust.md)) | MSRV 1.89 (its own CI leg), on the three targets | Linux x86-64 and Linux arm64: Supported (CI runs its conformance and its own tests, the MSRV check, and a GCC 8 link in `almalinux:8`). macOS arm64: Unverified until the conformance leg that `ci.yml` now has for it has run green (its first run stayed queued) |
| `SUSSURRANTE_WHISPER_LIB_PATH` pointing at an archive built with the published build script | — | Unverified |

Two static copies of libomp in one process abort with `OMP: Error #15`; the workaround (`KMP_DUPLICATE_LIB_OK=TRUE`), the macOS forked-child observation and the notices a binary carries are in the crate's README. The static object's C and C++ initialisers run before `main`, before `load()` can look at the CPU: a program that links the crate, run under QEMU with a CPU model below the baseline, starts and gets `cpu_unsupported` (checked on both Linux architectures, with controls; macOS arm64 has no CPU below the baseline). An unsupported target fails the crate's build, not a call.

## Go module

| Component | Constraint | Tier |
|---|---|---|
| `github.com/sussurrante/whisper-go` (*complete for spec 1.0, nothing released*: core install, models and the registry, the full error surface, file, buffer and samples input, abort through the context, the `whispertest` fake, the CLI; [#62](https://github.com/sussurrante/whisper/issues/62), [#63](https://github.com/sussurrante/whisper/issues/63)) | `go 1.26` (the floor; CI builds and tests with it), purego (beta, pinned), on the three targets | Supported. CI runs conformance (all three optional surfaces), `go vet` and the race tests on Linux x86-64, Linux arm64 and macOS arm64 with Go 1.26, and vet and the tests with the newest Go on Linux x86-64; it was green on all three targets on the branch before it landed (run 51453086258), and the run on `main` after the rebase is the one to confirm before release |

Not in v1; it follows the Rust crate and does not block the release ([ADR 0012](adr/0012-rust-go-and-laravel-rust-go-providers.md)).

## Laravel Rust and Laravel Go providers

Each is a separate package, versioned `0.x` on its own until its framework is 1.0 or documents its extension point. Floors follow the framework; CI runs the lowest and the latest supported framework release, and only a tested version is Supported ([ADR 0012](adr/0012-rust-go-and-laravel-rust-go-providers.md)). Both are expected to lose the language and the detected language, as the framework's transcription response has no field for them (confirmed for Rust from the source, [#64](https://github.com/sussurrante/whisper/issues/64); [upstream gap register](upstream.md)).

| Component | Constraint | Tier |
|---|---|---|
| Laravel Rust provider (`laravel-rust/`, a separate crate, name provisional; nothing released; [#66](https://github.com/sussurrante/whisper/issues/66)) | `laravel-rust` with its `ai` feature, 0.5.0 or newer; `rust-version` 1.99, edition 2024; the per-call helper `Whisper::transcribe` | **Supported** for `laravel-rust` 0.5.0 on Rust 1.99.0 (lowest) and for the latest 0.5.x release on the newest stable Rust, on Linux x86-64 (lowest and latest legs), Linux arm64 and macOS arm64 (latest leg only; the lowest is not run there). All four legs passed on the branch head before it was rebased onto `main`; the rebased head was verified on Linux only, its macOS legs were not run. Today the lowest and the latest are both 0.5.0. Other `laravel-rust` versions: Unverified |
| Laravel Go provider (`laravel-go/`, a separate module, path provisional; nothing released; [#67](https://github.com/sussurrante/whisper/issues/67)) | the `go.laravel.com` module (package `ai`), v0.5.0 or newer; `go 1.27`; registered by name (`AI_TRANSCRIPTION_PROVIDER=whisper`), which also makes the name a text provider that fails every prompt | **Supported only for the tested versions**: `go.laravel.com` v0.5.0 on Go 1.27.0 (lowest) and the latest release on the newest Go, as `laravel-go.yml` runs them. All four legs (lowest on Linux x86-64; latest on Linux x86-64, Linux arm64 and macOS arm64) passed on the branch, with the real Native core and no skipped test (run 51467311869). Today the lowest and the latest are both v0.5.0. Other `go.laravel.com` versions: Unverified |

Registration by name: not possible natively in `laravel-rust` 0.5.0 (confirmed from its source, [#64](https://github.com/sussurrante/whisper/issues/64); a loopback OpenAI-compatible entry is the one by-name route), where the provider is a per-call helper outside the framework's failover, fakes and events (the loopback route was not built); possible in `go.laravel.com` v0.5.0 from a package through a provider type that also implements `ai.TextProvider` ([#65](https://github.com/sussurrante/whisper/issues/65)).

## Audio

| Input | Requirement | Tier |
|---|---|---|
| Built-in formats: WAV (PCM), MP3, FLAC, OGG/Vorbis | none | Supported |
| M4A/AAC, Opus, audio from video | a user-installed ffmpeg (external decoder), auto-detected | Supported where CI installs ffmpeg; output compared under a tolerance class |

## Models

Every model in the model registry (the official whisper.cpp set, including quantized and `.en` models) is supported. A custom model is a path: it's loaded but never downloaded or verified.
