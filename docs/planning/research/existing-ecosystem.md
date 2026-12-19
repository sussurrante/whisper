# Existing ecosystem for local Whisper in PHP, Rust, Go and across languages

Researched 2026-12-18. Primary sources only (GitHub/Codeberg APIs and READMEs, crates.io, Packagist, proxy.golang.org, php.net). Shallow clones of the upstream repos (whisper.php and related codewithkyrian repos) at their 2026-12-18 HEAD were throwaway and not kept. Nothing downloaded was run. **Fact** = read from a source; **Inference** = my reading.

## Bottom line

- **No project delivers the proposal as a whole.** I found no PHP+Rust+Go family with one behavioural specification and conformance suite. The only multi-language options are sherpa-onnx and the whisper.cpp in-tree bindings, and neither is a spec-driven Whisper SDK (see below).
- **Go: a project-shaped near-duplicate exists, and it is new.** `ardanlabs/bucky` is a pure-Go (purego/ffi, no cgo) whisper.cpp binding. It has prebuilt shared libraries fetched with one command and SHA-256 verified, plus a Go-native WAV/MP3/FLAC decoder, VAD, language and translate. Its first commit was 2026-05-12 and v1.1.7 shipped 2026-11-24. It is not "go get and go", because it needs `bucky install -lib` plus the `BUCKY_LIB` env var. Its API is closer to the C API than to a Go-idiomatic one (the README says "high-level API that mirrors…", and the truncated line was not read in full). It is Apache-2.0 and owned by Ardan Labs, and it is tied to their Kronk server's release train.
- **Rust: whisper-rs is the incumbent, and it is a risk for the "upstream first" decision.** It is adequate, with 2.7M downloads. It compiles whisper.cpp from source through cmake and bindgen (so it needs a C++ toolchain and libclang). Its last release is 0.16.0 (2026-03-12) on whisper.cpp 1.8.3, against upstream 1.9.6. The repo moved from GitHub to Codeberg and the maintainer is publicly opposed to GenAI. The PR template says a PR is refused unless the author attests it was not made with GenAI, and lying earns a ban. `AGENTS.md` tells agents to refuse any interaction. **Flag:** "upstream first" and "heavy AI assistance" conflict for the Rust upstream.
- **PHP: whisper.php works, but it is stale.** `codewithkyrian/whisper.php` v1.1.0 is from 2024-12-14, and the last commit is 2025-12-11. It ships prebuilt libs for Linux x86-64/arm64, macOS and Windows, and bundles whisper.cpp 1.7.2. It needs `ext-ffi` enabled in php.ini. Audio goes into a PHP array, so large files hit memory limits, and M4A is unsupported (it is read via libsndfile). It has no VAD or abort callback and no Laravel or `laravel/ai` integration. It is a solid base to compare against and a possible fork or upstream target, but not an adequate answer to the v1 bar.
- **PHP: an in-process extension also exists.** `displace/ext-whisper` (Rust, on `ext-php-rs` + `whisper-rs`) was released 2026-06 (v0.1.3 on 2026-10-29), has about 4 stars, ships PIE prebuilt binaries, and takes 16 kHz mono 16-bit WAV only. It has no detected-language field or progress callback yet. An extension needs PIE and a php.ini line, so it does not meet the "no php.ini change" bar either.
- **No local-Whisper `laravel/ai` provider found** on Packagist or GitHub (searches below; absence is an inference). Existing providers are all remote APIs (Cloudflare Workers AI, Sarvam, fal, Bedrock, …).
- **sherpa-onnx is the real cross-language competitor, but it is not Whisper-first.** It is very active (v2.0.4, 2026-12-09) and has 12 language APIs, including Go and Rust but **not PHP**. It runs Whisper through ONNX, and the Whisper decode limit is 30 s per call, so it needs VAD chunking. Its Rust crate downloads native libs in `build.rs`, and the Go module ships prebuilt libs via cgo. Whisper is one of many models there. It is a viable alternative engine, not a replacement for "Whisper only".
- **Laravel adoption gap is the clearest open space:** a Composer-installable, queue-friendly local transcription provider for `laravel/ai`. Nothing found fills it.
- **Rust and Go gaps are narrower than PHP's.** Both already have working bindings. What is missing is zero-toolchain install (Rust), and a stable semver-tagged module path plus a Go-idiomatic API (Go official). Bucky closes much of the Go gap.
- **Premise check (for the grilling tickets, not decided here):** "independent implementations per language" would duplicate Bucky (Go) and whisper-rs (Rust). "Shared native core + thin per-language binding" would not, because none of them share a core or a spec. The differentiator is the spec, the conformance suite and the Laravel layer, not the bindings.

## PHP

### codewithkyrian/whisper.php (FFI binding)
- Repo https://github.com/CodeWithKyrian/whisper.php. MIT, 408 stars, 6 open issues, pushed 2025-12-11. Packagist `codewithkyrian/whisper.php` v1.1.0 (2024-12-14), 28k downloads. Requires `php ^8.1`, `ext-ffi`, `codewithkyrian/platform-package-installer` (`composer.json`, Packagist p2 API).
- Release cadence: one release in 2 years. Commits since 2025-01-01: 1 (`git log` in the clone). **Inference:** low-activity maintenance mode.
- Native delivery: **prebuilt**. `composer.json` points to GitHub-release tarballs per platform (`dist-linux-x86_64.tar.gz`, …). The repo also has `lib/<platform>/` with `libwhisper.so.1.7.2`, `libggml.so`, `libsndfile.so.1.2.2` and `libsamplerate.so.0.2.2`. The README says libs are downloaded on first context init. **Fact:** whisper.cpp **1.7.2** (Nov 2024; tag v1.7.2 published 2024-11-19) is bundled; current is v1.9.6.
- Platforms: Linux x86-64/arm64, macOS arm64 and x86-64, Windows x86-64 (README, `platforms.yml`).
- Features: timestamps (segments), language set or auto-detect (`detectLanguage`, `whisper_lang_auto_detect_with_state` in `WhisperState.php:225`), translate flag, progress callback (`withProgressCallback`), model auto-download of base models only (no quantized; issue #10). **No VAD and no abort callback** (grep of `src/`). Audio decoding goes through libsndfile/libsamplerate (WAV, MP3, OGG, Opus); **M4A is not supported** (issue #4, maintainer: patents). The README at one time listed M4A wrongly.
- Pain points (issues): glibc 2.28 host vs lib needing 2.29 (#1, fixed by rebuild); large audio runs out of memory because PCM is a PHP float array (#3, #7, maintainer comment); 502 under Laravel Herd/php-fpm, traced to Metal libs loading, with a user workaround of running inside `Concurrency::run` (#7), and Ubuntu server 502 unresolved (#8); `language=pt` still translates to English (#11, open); quantized models (#10, open).
- **FFI and php.ini:** the README says to uncomment `extension = ffi`. php.net: `ffi.enable` defaults to `"preload"`, which restricts FFI to the CLI SAPI and preloaded files (https://www.php.net/manual/en/ffi.configuration.php). **Inference:** under php-fpm, FFI use needs `ffi.enable=true`, which breaks the "no php.ini change" bar. Queue workers and Artisan (CLI) are fine.

### codewithkyrian/transformers-php (ONNX)
- https://github.com/CodeWithKyrian/transformers-php, Apache-2.0, 771 stars, 24 open issues, last commit 2025-09-15, v0.6.2 (tags). Needs `ext-ffi` plus `ffi.enable=true` in php.ini (README lines ~101-113). ONNX runtime comes as a platform-specific package, installed at `composer require` time on the target platform.
- **Fact:** the README task table marks **Automatic Speech Recognition as unsupported (❌)** (line 220 of the README). It is not an option for local Whisper today.

### Other PHP
- `b7s/whisper-php` (https://github.com/b7s/whisper-php): MIT, v1.2.52 (2026-07-03), created 2025-12-02, 23 stars. It **shells out to a whisper.cpp binary it compiles from source** during `vendor/bin/whisper-setup` (needs git, cmake, make, a C++ compiler), then downloads models and optionally ffmpeg. It has "speaker detection (experimental)", chunking, video support and SRT/VTT export. The README says "zero Laravel dependencies" (despite a Laravel-style fluent API). It is a CLI-subprocess design and confirms that subprocess packaging is already common in PHP. Needs `symfony/process`.
- `displace/ext-whisper` (https://github.com/DisplaceTech/ext-whisper): see the bottom line. MIT, PHP 8.3+, NTS binaries via PIE for macOS arm64 and Linux x86-64/arm64, no Windows. Input is **16 kHz mono PCM16 WAV only** (errors give an ffmpeg one-liner). Its roadmap lists audio decoding, word timestamps, detected language and a progress callback as future work. It is built on whisper-rs 0.16.0 (whisper.cpp 1.8.3). It ties into the author's own `displace/ai-contracts` rather than `laravel/ai` (README "Part of a stack"). **Inference:** useful evidence that "Rust core exposed to PHP" is feasible and already attempted.
- Others on Packagist: `cldt/whisper.php` (a fork of whisper.php, 2.2k downloads) and `phil/transcription` (self-hosted whisper.cpp server wrapper, 0 downloads).
- OpenAI-API clients (e.g. `tectalic/openai`, `symfony/ai-open-ai-platform`) are remote and out of scope.

### Third-party `laravel/ai` providers
Packagist searches ("laravel ai sdk provider", "laravel/ai provider", "laravel ai sdk transcription", "laravel-ai whisper", "whisper.cpp") on 2026-12-18 return only remote providers: `meirdick/laravel-cf-workersai` (transcription, Cloudflare), `padosoft/laravel-ai-regolo`, `clinically/laravel-ai-bedrock`, `jonaspauleta/laravel-ai-moonshot`, `dwivedianuj9118/laravel-ai-sarvam` (STT), `ianrodrigues/laravel-fal-ai`, `alex-volga/assemblyai-laravel` (not tied to the `laravel/ai` SDK). A GitHub repository search for local-whisper providers found nothing relevant. **Inference:** no local Whisper provider exists. The search tools are weak, so treat it as "none found", not "none exist". The `laravel/ai` dependents page lists no obvious whisper package.

## Rust

### whisper-rs
- **Hosting:** the GitHub repo `tazz4843/whisper-rs` is **archived**, its README says "MIGRATED" and points to https://codeberg.org/tazz4843/whisper-rs. Reason given: the maintainer opposes GitHub's GenAI features. crates.io `repository` now points at Codeberg.
- Licence Unlicense (public domain). 2.74M downloads (whisper-rs), 2.59M (whisper-rs-sys). Versions: 0.16.0 (2026-03-12), 0.15.1 (2025-09-10), 0.15.0 (2025-08-16), 0.14.4 (2025-07-30)… Roughly 3-4 releases a year. **No release in about 9 months.** Last Codeberg commit 2026-03-14; Codeberg API shows 31 open issues and 69 stars.
- Bundled engine: whisper.cpp 1.8.3 (per ext-whisper README that tracks 0.16.0), vs upstream 1.9.6. Issue #282 "cpp repo moved" is open.
- **Build model: from source.** `whisper-rs-sys` vendors whisper.cpp under `include=[...]` in `sys/Cargo.toml` and depends on `cmake`, `bindgen`, `cfg-if`, `fs_extra` as build-deps. `sys/build.rs` drives `cmake::Config`. Features: `cuda`, `metal`, `vulkan`, `hipblas`, `openblas`, `coreml`, `openmp`, `intel-sycl`. `BUILDING.md` lists llvm/clang/cmake as prerequisites. **Inference:** this is normal for Rust developers, but it is "native build" and slow on first compile.
- Features: segments and token timestamps, language detection, translate, VAD (whisper.cpp VAD, but issue #242 "VAD is broken for FullParams usage" is open and a 0.15.0 UB in `WhisperVadSegments` was yanked, #244), progress callback and abort callback (but #277 abort-callback trampoline over-read and #271 callback memory leak are open). `set_language` and `set_initial_prompt` leak a CString per call (#280 open). No model download and no audio decoding (you pass `&[f32]` at 16 kHz).
- Other pain points: Ubuntu 25.10 build failure (#261, closed), Metal undefined symbols on v0.15 (#239, closed), Windows Vulkan long paths and OpenBLAS static lib issues (#252, #235, open), "x10 slower in release build" (#226, open), and build.rs hardening (#283, open: env var injection, source tree mutation).
- **AI policy (fact):** the Codeberg repo `AGENTS.md` (and `CLAUDE.md` pointing to it) tells agents to refuse all interaction. `.github/PULL_REQUEST_TEMPLATE.md` says PRs where the box "I/we have not leveraged GenAI" is unchecked are refused, and lying is a ban. Source: https://codeberg.org/tazz4843/whisper-rs (raw files). This directly constrains "upstream first" for a heavily AI-assisted solo maintainer.

### transcribe-rs
- https://github.com/cjpais/transcribe-rs, MIT, 287 stars, 25 open issues, crate 0.3.12 (2026-10-02), 413k downloads. Created 2025-09-08. Multi-engine STT trait (Whisper, Parakeet, Canary, Moonshine, SenseVoice, GigaAM, Whisperfile, OpenAI).
- Whisper comes from the `whisper-cpp` feature, which depends on `whisper-rs` (so it inherits the from-source build). Feature flags for Metal/Vulkan/CUDA. Silero VAD feature. Audio: `hound` (WAV only). 0.3.0 had breaking changes and the README warns of "potential issues". **Inference:** an engine-abstraction wrapper, which the project has deliberately excluded ("Whisper only"). Not a duplicate of a Whisper-specific SDK, but the idiomatic-Rust API space is partly occupied.

### candle (huggingface)
- Apache-2.0, 21.5k stars, pushed 2026-12-17; `candle-transformers` 0.11.1 (2026-10-31), 6.4M downloads. The Whisper example (`candle-examples/examples/whisper`) is an **example binary, not a library API**. README: WAV input; language detection and multilingual supported; optional `symphonia` for decoding. Pure Rust, so no cmake or C++ toolchain. CPU speed vs whisper.cpp quantized models is **unconfirmed** (not measured here).

### ct2rs (CTranslate2)
- https://github.com/jkawamoto/ctranslate2-rs, MIT, 66 stars, crate 0.12.0 (2026-12-10), 82k downloads. Whisper via the `whisper` feature. **Builds CTranslate2 from source** (README: CMake and a C++ compiler needed). Uses the faster-whisper/CT2 model format, which differs from the GGML models the project assumes.

### Others
- `sherpa-onnx` crate (official): see the cross-language section. `sherpa-rs` (thewh1teagle, 0.6.8, 2025-10-05) is community and looks superseded by the official crate (**inference**).
- crates.io "whisper" search shows many tiny recent crates (e.g. `wxasr` 0.1.0, 0 downloads) and no other established whisper.cpp binding besides whisper-rs. **Inference.**

## Go

### whisper.cpp in-tree bindings (`bindings/go`)
- In https://github.com/ggml-org/whisper.cpp (MIT, 56k stars, 390 open issues). Active: last `bindings/go` commit 2026-11-20 (replacing `-fopenmp` with `-lgomp` after Go security release broke builds, issue #4169 closed), 2025-12-10 "Enable VAD for Go bindings".
- **cgo, build it yourself.** The README: compile `libwhisper.a` via `make whisper` in `bindings/go`, then set `C_INCLUDE_PATH` and `LIBRARY_PATH`. Tested on Darwin 12.6 x86-64, Debian arm64 and Fedora x86-64 (README, which looks dated).
- **No semver tags usable by `go get`:** the module is `github.com/ggerganov/whisper.cpp/bindings/go` and pkg.go.dev's proxy returns only a pseudo-version (`v0.0.0-20261211114348-c331e9ca30b5`). The module-path fix PR #3457 is still open (since 2025-10-07).
- Open memory leak reports: `SetVADModelPath` and `SetInitialPrompt` leak a C string (#4042, #4043, open); two others were fixed (#4041, #4133).
- Upstream whisper.cpp release assets: the `vX.Y.Z` tags (e.g. v1.9.6) have **zero assets**. Only the `bNNNN` builds carry CLI binaries (ubuntu x64/arm64, Windows, xcframework), with no macOS shared libraries or `libwhisper.so` bundle seen in the last three. **Inference:** there is no upstream prebuilt library to depend on, so any "prebuilt" delivery means this project (or a builder repo) builds and hosts the artefacts.
- API surface in `whisper.h` (current master): `whisper_vad_params`/`vad` full-params fields, `progress_callback`, `abort_callback`, `translate`, `whisper_lang_auto_detect`, `whisper_full_n_vad_segments`. Whisper.cpp's own CLI takes 16-bit WAV only (README), so decoding is a binding concern.

### ardanlabs/bucky (new, closest to the proposal)
- https://github.com/ardanlabs/bucky: Apache-2.0, 28 stars, created 2026-05-12, releases v1.1.5 (2026-10-16), v1.1.6 (2026-11-12), v1.1.7 (2026-11-24), 0 open issues. Pins whisper.cpp v1.9.6.
- go.mod: `ebitengine/purego`, `jupiterrider/ffi`, `go-mp3`, `mewkiz/flac`. **No cgo.** The module pulls in a very large indirect dependency tree (AWS, GCP, gRPC) via `hashicorp/go-getter`, which is used by the installer. **Inference:** that is heavy for a library, but the sub-packages may isolate it.
- Native delivery: `bucky install -lib ./lib` downloads shared libs from `ardanlabs/bucky-builder`, verifies the archive against a manifest, and pins the manifest's SHA-256. Then `export BUCKY_LIB=…`. Linux (CUDA 13 builds), macOS and Windows are mentioned (INSTALL.md not read in full; exact OS/arch matrix **unconfirmed**).
- Features: model load, `whisper_full`, segments and tokens, VAD, language, translate (`examples/translate`), word-level timestamps (`examples/words`), streaming (`examples/streaming-realtime`), audio decoding for WAV/MP3/FLAC, CLI incl. `model get|info|list`. Progress/abort/context-cancellation support **unconfirmed** (not found in README).
- Governance: owner is an Ardan Labs managing partner. Used by Kronk (v1.33.4, 2026-12-10) for an OpenAI-compatible transcription endpoint (kronk README). Breaking whisper.cpp changes force coordinated releases.

### Other Go
- `mutablelogic/go-whisper` v0.2.1 (2026-12-09), Apache-2.0, 193 stars: primarily an HTTP **server** plus Go client (Docker image with CUDA/Vulkan), engines whisper.cpp, Parakeet and llama.cpp TTS. The server is built with cgo and submodules (README, build guide). It is a deployed-server product, which is out of scope for a local library.
- `ardanlabs/kronk` (884 stars, v1.33.4): Go SDK + model server wrapping llama.cpp and Bucky. LLM-centred.
- `sashabaranov/go-openai` etc. are remote.
- **Pure-Go Whisper:** not found. A GitHub search ("whisper pure go ggml") returned nothing relevant (**inference:** none established).
- `k2-fsa/sherpa-onnx-go` v1.13.8 (2026-09-11) plus platform packages (`sherpa-onnx-go-linux`): cgo with prebuilt libraries inside Go modules (**inference** from module structure; not opened).

## Cross-language

### sherpa-onnx
- https://github.com/k2-fsa/sherpa-onnx, Apache-2.0, 16.7k stars, 710 open issues, pushed 2026-12-18, v2.0.4 (2026-12-09). Supports 12 languages: C++, C, Python, JavaScript, Java, C#, Kotlin, Swift, Go, Dart, Rust, Pascal (README). **No PHP.**
- Whisper is **one of many ASR models**, run via ONNX Runtime (tiny.en etc. as tarballs). Features: spoken language ID with Whisper, Silero VAD, TTS, diarization, punctuation, and so on. Whisper limit (maintainer comment on issue #931): max 30 s per decode, longer audio must be chunked, "we provide VAD + ASR". Recent Whisper bugs: greedy search stops at 6 tokens/s and truncates Tamil/Hindi/Thai (#4209, closed 2026-11-16), n_text_ctx cap (#4412, closed), Python UTF-8 failure for byte-level BPE models (#4490, open).
- Native delivery: Rust crate `sherpa-onnx` 2.0.4 (1.17M downloads) depends on `sherpa-onnx-sys`, whose `build.rs` **downloads the native libs from GitHub releases** at build time (static by default; `SHERPA_ONNX_LIB_DIR` override; `docs.rs` skip). The example README says "the first build may download the matching native libraries".
- **Inference:** a strong alternative for Rust and Go, and it proves the "download a prebuilt native lib" pattern at scale. It is not a replacement for the whisper.cpp engine choice (ONNX Whisper models, 30 s window, no PHP).

### whisper.cpp itself
- Provides in-tree bindings for Go, Java, JavaScript and Ruby (`bindings/`, GitHub contents API). No PHP or Rust bindings in-tree.

### Python (reference, not in scope)
- `SYSTRAN/faster-whisper` (MIT, 27.6k stars) is the de-facto Python path via CTranslate2. Not a candidate for PHP/Rust/Go.

## Gap table

Legend: S solved, P partial, M missing. "Installable without native setup" = composer/cargo/go get plus at most one documented command, no toolchain, no php.ini change.

| Capability | PHP | Rust | Go |
|---|---|---|---|
| Local Whisper binding exists | S (whisper.php; ext-whisper; b7s CLI wrapper) | S (whisper-rs) | S (in-tree cgo; Bucky) |
| Actively maintained / current engine | P (whisper.php: engine 1.7.2, 1 commit in 2025; ext-whisper: 1.8.3) | P (whisper-rs: 1.8.3, no release for 9 months, 31 open issues) | S (Bucky 1.9.6; in-tree tracks master) |
| Installable without native setup | P (whisper.php: prebuilt but `ext-ffi` + FPM `ffi.enable`; ext-whisper: PIE + php.ini; b7s: needs cmake build) | M (cmake + C++ + libclang build) | P (Bucky: one install command + env var; in-tree: M) |
| Timestamps (segment / word) | S / P | S / S | S / S |
| Language detection | S (whisper.php); M in ext-whisper | S | S |
| Translate | S (bug #11 open) | S | S |
| VAD | M (whisper.php); b7s: "speaker detection" only | P (broken in FullParams, #242) | S (Bucky; in-tree since Dec 2025) |
| Progress / abort | P (progress only, no abort) | P (both exist, with open soundness bugs) | P (Bucky: unconfirmed; in-tree: not confirmed) |
| Model download + cache | P (base models only, no quantized) | M (not in whisper-rs; transcribe-rs? not confirmed) | S (Bucky `model get`) |
| Audio decoding beyond WAV | P (libsndfile: MP3/OGG; no M4A; whole file into PHP array) | M (WAV via hound/transcribe-rs) | P (Bucky: WAV/MP3/FLAC) |
| Large audio / streaming memory | M (OOM reports) | P (caller-managed) | P |
| `laravel/ai` provider | M (none found) | n/a | n/a |
| Shared spec and conformance suite across languages | M | M | M |

## Which proposed packages would duplicate something adequate?

- **Go package (spec-conformant SDK):** the nearest overlap. Bucky already covers install, models, decoding, VAD and translate in a purego design with pinned prebuilt libs. **Duplication risk is real but partial:** Bucky's API shape, release coupling to Kronk and heavy dependency tree are open questions, and it has no connection to the shared spec. Options for grilling: build on Bucky (as a dependency or a contribution), build a thin Go package over the same libs, or build independently. Evidence only; not decided here.
- **Rust package:** whisper-rs is adequate as a *binding*. A new crate would duplicate it unless it adds the install story (prebuilt libs) or the spec layer (model cache, audio floor, result types). Upstream contribution is likely blocked by the AI policy above, so a wrapper crate on top of `whisper-rs-sys`, or a separate sys crate, is the likely shape (**inference**).
- **PHP package:** whisper.php partially covers it but is stale, not Laravel-aware, FFI-ini-bound, and has OOM and M4A issues. The v1 bar (queue/Octane, `laravel/ai`, no php.ini edit) is **not met** by any PHP package found. A new PHP package is justified on evidence, but it could consider contributing to or forking whisper.php (MIT) rather than starting from nothing.
- **Laravel provider:** nothing found; no duplication.
- **Spec + conformance suite:** nothing like it found in any ecosystem; no duplication.

## Open / unconfirmed

- Bucky: exact OS/arch matrix and glibc floor (INSTALL.md not read); progress, abort or context cancellation; whether the go-getter dependency tree sits in the core package or only in the CLI; real install-failure reports (only 33 PRs-as-issues, 0 open issues, so little signal).
- Whether the whisper.php release tarballs match the committed `lib/` (the clone shows whisper.cpp 1.7.2 libs; release assets were not downloaded).
- PHP FFI behaviour under php-fpm: derived from php.net's description of `ffi.enable=preload`, and consistent with issues #7/#8, but not reproduced. Distribution defaults (Docker images, Herd) were not checked.
- `ext-whisper`'s PIE install requirements (does PIE write php.ini?) not checked.
- candle and ct2rs performance relative to whisper.cpp, and transcribe-rs's model download features, not checked.
- Completeness of the "no local `laravel/ai` provider" claim: Packagist and GitHub search are keyword-based; private repos and very recent packages can be missed.
- whisper.cpp's current prebuilt-asset story was inferred from the last three `bNNNN` releases only.
- Sherpa-onnx's 30 s Whisper limit is from a maintainer comment on an old issue (#931, date not checked); it may have changed.
