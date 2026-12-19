# whisper.cpp — C API, stability, packaging, alternatives

Sources: shallow clone of https://github.com/ggml-org/whisper.cpp at `master` (HEAD c331e9c, after v1.9.6 / 2026-11-23; last `whisper.h` commit 2026-11-26) in a throwaway dir; `gh api` for releases, commit history and issues; the upstream release asset `whisper-bin-ubuntu-x64.tar.gz` from release `b5907` (downloaded, listed and inspected with `readelf` only — nothing executed). Paths like `include/whisper.h:NNN` are relative to the clone. Nothing was built, run or installed. "Inference" marks my own reasoning.

## Bottom line

- **Sound engine, but not ABI-stable by contract.** The C API is a plain `extern "C"` surface with everything the ticket lists (transcribe/translate, lang-detect, segment+token timestamps, DTW, progress/abort/new-segment callbacks, Silero VAD, initial prompt, temperature fallback, greedy/beam). Project is hugely active (56k★, ~weekly releases, MIT). But `whisper_full_params` and `whisper_token_data` are passed/returned **by value** and have grown by mid-struct insertion without an SOVERSION bump (`carry_initial_prompt` inserted mid-struct in 85871a9, 2025-10-10; `t_dtw_start` appended to `whisper_token_data` in 868e555, 2026-11-25; `vad*` fields in e41bc5c). `SOVERSION` has been `1` throughout. **Bindings must pin an exact whisper.cpp version and ship the matching library**; never link against a system-wide libwhisper. Consequence for FFI (PHP FFI especially): struct layouts must be generated per pinned version, or (better) hidden behind a thin C shim owned by this project.
- **Upstream is tightening this:** since Aug–Nov 2026 ggml-org has formal semver ("dist: releases and versioning", ggml discussion #1579), `ggml` reached 1.0.0, and the release workflow now runs an API/ABI check against the previous tag (whisper.cpp PR #4185, `scripts/check-release-apiabi.sh`). It gates releases, not the nightly/master. Nothing promises a major bump on struct growth; treat as best-effort until proven over a few releases.
- **Cancellation is coarse.** `abort_callback` is only checked *after* each whole encode or decode step (`src/whisper.cpp:2521, 3043`); the scheduler-based compute path never forwards it into ggml (`src/whisper.cpp:172-195`; open complaint #3718, closed stale 2026-09-07, still true at HEAD). Inference: on CPU a 30 s window encode of a large model takes seconds to tens of seconds, so abort latency ≈ one encoder pass. `encoder_begin_callback` (return false ⇒ abort) is checked before each 30 s window and, since PR #3936 (merged 2026-09-08), on the language-detect path. A hard timeout (laravel/ai's 30 s default) therefore cannot be honoured promptly in-process for big models — this is the strongest in-process-vs-subprocess argument.
- **Progress is coarse:** fires once per 30 s decode window (`src/whisper.cpp:7202`), computed from `seek`; no finer granularity.
- **Concurrency model: one context, several states is supported by the API but not exercised upstream.** `whisper_init_*_no_state` + `whisper_init_state` + `*_with_state` exist; `whisper_full_parallel` itself creates extra states and runs them in threads on one context (`src/whisper.cpp:8025-8055`). Header: thread-safe "as long as the same whisper_context is not used by multiple threads concurrently" (`include/whisper.h:45`, ambiguous w.r.t. states). Upstream `whisper-server` serialises on a mutex (`examples/server/server.cpp:652,833`); the Go binding never uses `_with_state` (grep: no hits). Treat shared-weights/multi-state as "designed, unproven" → needs a spike before an ADR relies on it. Default model memory (README): tiny ~273 MB … large ~3.9 GB per loaded context.
- **Models:** only the legacy `ggml` single-file format (magic `0x67676d6c`, `src/whisper.cpp:1510`) — **not GGUF**. Quantised variants (q5_0 etc.) load as the same format. Canonical downloads are at `huggingface.co/ggerganov/whisper.cpp`; the upstream README lists a **SHA-1** per model (`models/README.md:44-61`) — checksum source for the registry exists but is SHA-1 only. VAD model is a separate ~864 KB file `ggml-silero-v6.2.0.bin` (`huggingface.co/ggml-org/whisper-vad`).
- **Upstream ships linux binaries but not a ready-made SDK artefact:** per-tag `vX.Y.Z` releases have **zero assets** (v1.9.6, 1.9.5, 1.9.4, 1.9.3); assets sit on the sibling `bNNNN` *pre-release* tags: `whisper-bin-ubuntu-{x64,arm64}.tar.gz`, Windows zips, and an **xcframework (macOS/iOS static framework)** — **no macOS CLI/dylib tarball**. The ubuntu tarball contains `libwhisper.so.1.9.6`, `libggml*.so`, ~15 `libggml-cpu-<arch>.so` runtime-selected CPU variants (built `-DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_NATIVE=OFF`, RUNPATH `$ORIGIN`), ~10 MB; max GLIBC symbol needed **2.34** (readelf of libggml-cpu-x64.so), plus `libgomp.so.1` + `libstdc++.so.6` runtime deps. Built on ubuntu-22.04 runners. So for Linux v1 we can start from upstream's recipe; **macOS arm64 and glibc floor must be built by us** (own CI, Metal on by default on Apple).
- **Audio decoding is NOT in the library.** `whisper_full` takes `const float*` 16 kHz mono PCM. The upstream examples decode WAV/MP3/FLAC (miniaudio, public-domain/MIT-0) and Vorbis (stb_vorbis, public domain) in-process and resample/downmix to 16k mono f32 (`examples/common-whisper.cpp:12-27, 96`), with optional ffmpeg (`WHISPER_COMMON_FFMPEG`) for the rest. No AAC/M4A decoder (miniaudio has none — inference from its decoder list). These example files are reusable vendoring candidates (licences below) — a "shared native decode piece" is cheap to build.
- **Alternatives don't beat it for this project's constraints** (see §8): faster-whisper/CTranslate2 has no C API (C++/Python), candle is Rust-only, sherpa-onnx has a C API + Go/Rust wrappers and wins on multi-language bindings but loses on Whisper feature depth (segment-level timestamps only in its config listing; no token/DTW, no abort) and bundles ONNX Runtime.
- **Two things that reshape or threaten the plan (flags, not decisions):**
  1. **Upstream AI-contribution policy** — whisper.cpp's `AGENTS.md`/`CONTRIBUTING.md` reject PRs that are fully/predominantly AI-generated, require disclosure, and forbid AI-written PR text/replies. The map's "upstream first" rule plus "solo maintainer with heavy AI assistance" conflict directly: upstream fixes (e.g. the abort wiring) would need to be human-authored, or sit as workarounds in a carried patch.
  2. **whisper-rs** (the obvious Rust binding) moved from GitHub (archived, last push 2025-07-30) to Codeberg; its maintainer states opposition to GenAI tooling — consider this for any Rust-side upstreaming and for deciding whether the Rust package depends on it at all.
- **New fact:** v1.9.0 added NVIDIA **Parakeet** inside the same repo (`src/parakeet.cpp`, separate `libparakeet`, same `ggml`). The standing "Whisper only, honestly named" decision still holds, but the engine now has a second model family that the SDK could (not must) ignore.

## 1. Stability: versioning, cadence, ABI

- Version: `WHISPER_VERSION_{MAJOR,MINOR,PATCH}` = 1.9.6 (`CMakeLists.txt:6-9`). Library `VERSION 1.9.6`, `SOVERSION 1` (`src/CMakeLists.txt:208-216`); `ggml` is `1.2.0` in-tree with `SOVERSION 1` (`ggml/CMakeLists.txt:6-8`, `ggml/src/CMakeLists.txt:206-207`); the shipped tarball has `libggml.so.1.0.0` (release b5907 built from an earlier sync). CMake package config uses `COMPATIBILITY SameMajorVersion` (`CMakeLists.txt:236-239`).
- Release cadence (https://github.com/ggml-org/whisper.cpp/releases): v1.8.5 2026-05-29, 1.8.6 06-02, 1.8.7 06-16, 1.9.0 06-17, 1.9.1 06-19, 1.9.2 08-04, 1.9.3 08-20, 1.9.4 09-11, 1.9.5 10-06, 1.9.6 11-23 — ≈ one tag every 2–6 weeks; plus `bNNNN` pre-release tags with binaries.
- `whisper.h` change log (via `gh api .../commits?path=include/whisper.h`): 2025: 4 commits (add `no_speech_prob_from_state` 2025-01-09; VAD 2025-05-12; `whisper_version()` 2025-06-26; `carry_initial_prompt` 2025-10-10). 2026: 5 commits (stateless VAD/reset 04-17; VAD time-mapping 07-01 ×2; DTW start time 11-25; named struct types 11-26). Roughly one header change every 2–3 months; recent ones all *additive* in functions, but three altered by-value struct layouts:
  - `carry_initial_prompt` inserted between `initial_prompt` and `prompt_tokens` in `whisper_full_params` — shifts every later field (diff of 85871a9).
  - `vad`, `vad_model_path`, `vad_params` appended at the end of `whisper_full_params` (e41bc5c).
  - `t_dtw_start` appended to `whisper_token_data`, a struct *returned by value* by `whisper_full_get_token_data` (868e555).
- Therefore a binding compiled against 1.9.5 headers and run against 1.9.6+ would mis-read parameters silently. Whisper-cli/examples are rebuilt in-tree, so upstream never hits this.
- Upstream's new gate: PR #4185 (merged before v1.9.6) adds `abi-compliance-checker`/`abigail` comparison to `make-release` (`.github/workflows/make-release.yml:16-24,45-57`, `scripts/check-release-apiabi.sh`). It exits non-zero on incompatibility and can be skipped via an input flag. Policy doc: https://github.com/ggml-org/ggml/discussions/1579 (semver for tagged releases; release tags only cut when the in-tree ggml equals the released ggml, so linking a system ggml is "guaranteed compatible").
- Practical rule (inference): pin exact `X.Y.Z`; record `whisper_version()` (added 2025-06-26) and refuse to load a mismatched library at runtime; avoid calling by-value struct functions across FFI where a C shim can wrap them (`whisper_full_params_by_ref` / `whisper_full_default_params_by_ref` exist and return heap pointers — helps FFI but not layout drift).
- Helper gotchas at `whisper_full_default_params`: `language` defaults to **"en"**, `print_progress`/`print_timestamps` default **true** (stderr noise), `n_threads = min(4, hardware_concurrency)`, `no_context = true` (`src/whisper.cpp:6100-6140`).

## 2. Capabilities (all verified in `include/whisper.h`)

| Need | API | Notes |
|---|---|---|
| Transcribe / translate→EN | `whisper_full*`, `params.translate` (`:496`) | translate is to English only |
| Language detect | `whisper_lang_auto_detect*(ctx, offset_ms, n_threads, float* lang_probs)` (`:376-392`); in-run: `language=NULL/""/"auto"` or `detect_language` | probs array size `whisper_lang_max_id()+1`; needs `whisper_pcm_to_mel` first (extra encoder pass). `whisper_full` only exposes the winner via `whisper_full_lang_id` (`:588`); the probs it computed internally are local and discarded (`src/whisper.cpp:7008`). → Detected language *and* its confidence needs a second call; relevant to the missing language field in `laravel/ai`'s response (ticket 01) |
| Segment timestamps | `whisper_full_get_segment_t0/t1` | **centiseconds** (10 ms units) |
| Token timestamps | `token_timestamps` (experimental), `whisper_token_data.t0/t1`; `whisper_full_get_token_t0/t1` map back to original timeline under VAD | |
| DTW token timestamps | `context_params.dtw_token_timestamps` + `dtw_aheads_preset` (per-model presets up to LARGE_V3_TURBO) → `whisper_full_get_token_dtw_t0/t1` (new 2026-11-25) | marked `[EXPERIMENTAL]`; requires matching preset per model |
| Progress | `progress_callback(ctx,state,int pct,ud)` | once per 30 s window (`src/whisper.cpp:7202`) |
| Abort | `abort_callback` (ggml type) + `encoder_begin_callback` | see Bottom line; return codes -2…-9 distinguish failure sites (`src/whisper.cpp:6989-7669`), no distinct "aborted" code (-6 covers encoder-abort/failure) |
| New segment | `new_segment_callback(ctx,state,n_new,ud)` | invoked on the thread running `whisper_full`; **PHP FFI callbacks from the same thread are OK, but a callback must not throw/longjmp through C** (inference) |
| VAD | built-in Silero: `params.vad`, `vad_model_path`, `vad_params` (threshold, min speech/silence ms, pad, overlap); standalone `whisper_vad_*` API; `whisper_full_n_vad_segments` + `_t0/_t1` expose boundaries | model file separate (see Bottom line). Cheap to include — one bool + one path |
| Initial prompt | `initial_prompt`, `prompt_tokens`, `carry_initial_prompt` | max ≈ `n_text_ctx/2` tokens (224) |
| Temperature fallback | `temperature`, `temperature_inc`, `entropy_thold`, `logprob_thold`, `no_speech_thold` | |
| Greedy / beam | `strategy`; `greedy.best_of`, `beam_search.beam_size` (`patience` "not implemented") | |
| Threads | `params.n_threads` (+ `GGML` OpenMP pool). Default min(4, hw). | Output variance with thread count: **not documented**; inference — greedy decoding at temperature 0 can differ in the last bits with different reduction orders on CPU; verify empirically (conformance tolerance). |
| Diarisation | `tdrz_enable` tinydiarize speaker-turn flags (only with `*-tdrz` models) | not true speaker ID; laravel/ai's `diarize()` can't be honestly satisfied |
| Other | grammar, logits-filter callback, `suppress_regex`, `audio_ctx`, `offset_ms/duration_ms`, `no_speech_prob` per segment | |

## 3. Lifecycle & threading

- `whisper_context` = model weights + hparams + vocab; `whisper_state` = KV caches (self/cross/pad), scheduler buffers, mel, logits, results (`src/whisper.cpp:833-857`, `whisper_init_state` at `:3457`). The context-API (`whisper_full(ctx…)`) uses `ctx->state`, the "default state" created at init (`:3872-3903`); `*_no_state` variants skip it.
- Header contract: "thread-safe as long as the sample whisper_context is not used by multiple threads concurrently" (`:44-46`); `whisper_full` "Not thread safe for same context" (`:677`); `whisper_full_parallel` runs states of one context in parallel threads internally (`src/whisper.cpp:8025-8055`).
- Not found upstream: any doc stating per-state memory size, or tests of N external threads each with own state on one ctx. Inference from the code: weights are shared read-only, so N states ≈ 1× weights + N× (KV caches + compute buffers). Needs a measurement spike.
- Free order: `whisper_free_state` before `whisper_free`. `whisper_log_set` installs a global logger (global state ⇒ one callback per process).
- GPU: `use_gpu` and `flash_attn` both **default true** in `whisper_context_default_params` (`src/whisper.cpp:3721-3735`). With `GGML_BACKEND_DL` the GPU/CPU backends are loaded as `.so` from the library directory at runtime; a CPU-only SDK must set `use_gpu=false` (or ship no GPU backends) to avoid surprises on Mac (Metal is default on there).

## 4. Models

- Loader reads the legacy `ggml` container: magic, hparams (incl. `ftype` with quantisation version), mel filters, vocab, tensors (`src/whisper.cpp:1510-1582`); loaders from file, buffer, or a custom `whisper_model_loader` vtable (read/eof/close) — the last allows streaming models from memory/PHP stream.
- Quantised types (q4_0…q8_0, q5_0…) are supported via `ggml` ftype; produced with `whisper-quantize`; prequantised files are on HF (README, `models/README.md`). **GGUF whisper files are not supported.** Models are not tied to engine *releases* in any documented way, but the format is legacy-frozen; (inference) low risk.
- Model list with SHA-1 and sizes: `models/README.md:44-61` (e.g. `large-v3-turbo-q5_0` 547 MiB, `base` 142 MiB, `small` 466 MiB). Download source `https://huggingface.co/ggerganov/whisper.cpp` (`models/download-ggml-model.sh:9`). Fine-tuned/distil models via conversion scripts.
- Core ML encoder / OpenVINO / ANEForge encoders need extra side-car files next to the model; out of CPU-only v1 scope.

## 5. Build & backends

- Options (`ggml/CMakeLists.txt`): `GGML_NATIVE` (default tied to host; **must be OFF for portable binaries**), `GGML_BACKEND_DL` (backends as `.so`, requires shared libs, line 86), `GGML_CPU_ALL_VARIANTS` (x86 multi-variant, line 183; on arm64 upstream instead uses `-DGGML_CPU_ARM_ARCH=armv8-a`, so **no runtime feature dispatch on arm64** — single baseline build), `GGML_STATIC`, `GGML_OPENMP` (ON), `GGML_METAL` (default on Apple), `GGML_CUDA`, `GGML_VULKAN`, `GGML_BLAS`, `GGML_CPU_REPACK`. Whisper: `BUILD_SHARED_LIBS`, `WHISPER_USE_SYSTEM_GGML`, `WHISPER_COREML`, `WHISPER_OPENVINO` (`CMakeLists.txt:77-118`).
- Upstream release CI (`.github/workflows/release.yml:84-135`): ubuntu-22.04 x64 + arm64 CPU, Windows (CPU, BLAS, CUDA 11.8/12.4/13.x, OpenCL-Adreno), macOS → xcframework only (`:801-856`). No musl, no macOS dylib/CLI tarball.
- Verified contents of `whisper-bin-ubuntu-x64.tar.gz` (b5907): see Bottom line. `libgomp.so.1` dependency (OpenMP) exists; (inference) minimal containers may lack it → either build with `-DGGML_OPENMP=OFF` or bundle.
- Static vs shared: Go bindings in-tree use cgo and the Makefile builds static libs; a single shared `libwhisper` is what PHP FFI (`FFI::cdef` + `dlopen`) and Rust `-sys` linking both need. Static linking of `libwhisper.a`+ggml is the usual Go/Rust route.
- Existing bindings in-tree: `bindings/{go,java,javascript,ruby}`; Go CI `bindings-go.yml` exists. No PHP binding found in-tree.

## 6. Audio

- Input contract: 16 kHz mono float32 in [-1,1] (`WHISPER_SAMPLE_RATE 16000`, `whisper_full(…, const float* samples, int n_samples)`); `n_samples` is `int` ⇒ ~37 h cap at 16 kHz, memory 64 KB/s of audio; whisper.cpp windows internally at 30 s (`WHISPER_CHUNK_SIZE`) with sliding `seek`, so long files are fine.
- Upstream CLI only reads 16-bit WAV by default (README:102-106 says convert with ffmpeg); the *examples* common code (`examples/common-whisper.cpp`) uses miniaudio (WAV/MP3/FLAC) + stb_vorbis (OGG Vorbis), converting to f32 at 16 kHz and optionally mono/stereo, from file or memory buffer (`read_audio_data(const char* buf, size_t, …)` in `examples/common-whisper.h`); ffmpeg path only if built with `WHISPER_COMMON_FFMPEG`. `examples/miniaudio.h` v0.11.24.
- M4A/AAC/Opus: no built-in decoder in that path (inference); stays on the ffmpeg path or a separate decoder.

## 7. Licences

- whisper.cpp: MIT, "Copyright (c) 2023-2026 The ggml authors" (`LICENSE`); ggml MIT (`ggml/LICENSE`, not re-verified line by line).
- Examples-only vendored code: miniaudio — "public domain or MIT-0" (`examples/miniaudio.h:2`); stb_vorbis — public domain (`examples/stb_vorbis.c:1`); `json.hpp` (nlohmann, MIT) — examples only. None of these end up in `libwhisper` itself.
- Silero VAD model: upstream snakers4/silero-vad (MIT per its repo — **not re-verified here**); converted weights hosted at `huggingface.co/ggml-org/whisper-vad`.
- Whisper model weights: OpenAI, MIT (https://github.com/openai/whisper/blob/main/LICENSE — not re-fetched in this ticket; model-licensing is for the models ticket).
- Runtime: `libgomp` (GCC runtime library exception), `libstdc++`.

## 8. Alternatives (brief)

| | whisper.cpp | CTranslate2 / faster-whisper | sherpa-onnx | candle |
|---|---|---|---|---|
| Licence / activity | MIT, push daily | CT2 MIT, v4.9.4 2026-12-17; faster-whisper MIT, last release v1.2.1 2025-10-31 | Apache-2.0, v2.0.4 2026-12-09 | Apache-2.0, active |
| Public native API | **C** (`whisper.h`) | C++ (`include/ctranslate2/models/whisper.h`) + Python; no C API found in repo root listing | **C** + C++ API (`sherpa-onnx/c-api/c-api.h`), wrappers for Go, Rust, many others (examples dirs `go-api-examples`, `rust-api-examples`) | Rust crate only |
| Whisper features | full list above | strong (VAD, word timestamps via faster-whisper — Python layer) | config exposes Whisper task + segment-level timestamps; (inference) no DTW/abort/token API | whisper example only |
| Prebuilt libs | Linux x64/arm64 (upstream), Apple xcframework, Win | Python wheels | shared libs for linux x64/aarch64, osx-arm64, win, plus many others per release (313 assets) | none (compile with cargo) |
| Weight | ~10 MB tarball; no ONNX RT | needs CT2 + (CUDA/oneDNN/MKL/Ruy) | bundles ONNX Runtime (large) | n/a |
| Models | ggml | CT2 conversion of HF | ONNX exports | safetensors/GGUF |
| What would make it better | – | GPU-first server stacks / batched throughput; not a PHP-FFI story | **if** multi-language support with first-party wrappers (Go, Rust, plus C for PHP FFI) outweighed whisper-specific features, and a non-Whisper model catalogue (Parakeet, SenseVoice, …) were wanted — which the "Whisper only" decision excludes | pure-Rust purity for the Rust package only, at the cost of no shared core |

Verdict (evidence-based, no decision taken): whisper.cpp remains the only engine with a compact Whisper-complete C API and portable prebuilt CPU libs; sherpa-onnx is the credible fallback for the *binding* problem but not for Whisper feature depth.

## Open / unconfirmed

- Per-state memory cost and true concurrent-state safety (needs spike: N threads × `whisper_full_with_state` on one ctx, measure RSS, check ordering/globals such as `whisper_log_set`).
- Abort latency in seconds on a typical CPU/model (inference only; measure `tiny`…`large-v3-turbo` on a 30 s window with an abort_callback flag).
- Thread-count dependence of output (determinism) — no upstream statement.
- Whether the new ABI check actually covers `whisper_full_params`/`whisper_token_data` by-value layout changes and what upstream will do (major bump? ignore?) — policy page is one release old.
- macOS: no upstream dylib; whether the xcframework's static libs are directly linkable outside Xcode (Rust/Go/PHP), and Metal default (we want CPU-only v1) → own build needed. arm64 Linux has no runtime CPU-variant dispatch (single `armv8-a` baseline).
- glibc floor: observed ≤ 2.34 for upstream x64 (ubuntu-22.04 runner); our own builds can choose lower with an older base image — support-matrix ticket.
- `libgomp` availability on minimal PHP/Docker images (inference only).
- Silero VAD model licence text and Whisper model licence text were not fetched in this ticket.
- Whether upstream would accept an abort-callback fix from an AI-assisted author (policy says predominantly-AI PRs are rejected) — see flag above.
- sherpa-onnx Whisper feature coverage was read only from `c-api.h` struct names (lines ~902-921), not its docs.
