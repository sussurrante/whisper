# Native core spike: findings

Throwaway spike for the ticket [Can a Rust Native core be built for all v1 targets and driven from PHP via FFI and CLI with identical output?](https://github.com/sussurrante/whisper/issues/13). Run on 2026-12-19. Nothing here is meant for production.

## What was built

A Cargo workspace over whisper.cpp **v1.9.6** (`96ec4d98`):
- **`crates/whisper-sys`:**
  - `build.rs` builds whisper.cpp statically with the `cmake` crate. It forces a `Release` profile and sets `WHISPER_BUILD_IS_DEV=OFF`. It also sets `GGML_NATIVE=OFF`, `GGML_BACKEND_DL=OFF`, `GGML_OPENMP=OFF`, and turns Metal, BLAS and Accelerate off.
  - It uses one ISA baseline per target: x86-64-v3 class (AVX, AVX2, FMA, F16C, BMI2; no AVX-512 or VNNI) and arm64 `armv8.2-a+dotprod+fp16`.
  - It asserts that the source sits at the pinned commit.
  - `shim/shim.c` is the only code that touches whisper.cpp's by-value structs (`whisper_context_params`, `whisper_full_params`). Rust declares only scalar/pointer functions by hand: no bindgen, no libclang.
- **`crates/core`:** content-sniffed decoding with Symphonia 0.5 (WAV, MP3, FLAC, OGG/Vorbis), mixdown to mono, rubato `FftFixedIn` resampling to 16 kHz, options JSON (`language`, `threads`, `prompt`; unknown fields rejected), and the result JSON.
  - **Result JSON:** `text`, `language`, `segments[{start_ms,end_ms,text}]`.
  - **Diagnostics:** a separate `diag` object (timings, callback counts, off-thread counts). The result holds nothing run-dependent.
  - **Callbacks:** trampolines record which thread they fire on, and never call into the host from a worker thread.
- **`crates/ffi`:** the `libwsp_native` cdylib. The ABI is [include/wsp.h](crates/ffi/include/wsp.h): an opaque model handle; path, buffer and samples inputs; options JSON in and an envelope JSON out; `wsp_string_free`; typed progress and abort callbacks plus `user_data`. Panics are caught at the boundary.
- **`crates/cli`:** the `wsp` binary. It writes the envelope to stdout and progress as JSON lines to stderr. `wsp load` only times the model load.
- **`crates/core/examples/rustlib.rs`:** the "Rust library" path, with the core used in-process.
- **[php/harness.php](php/harness.php):** a PHP FFI driver (`FFI::cdef` over `wsp.h`).
- **[compare.py](compare.py):** byte-compares the raw `result` payloads, with no re-serialisation.
- **[ci/](ci/):** the GitHub Actions workflow for the 3 targets, plus `run-checks.sh`. It ran on the private scratch repo, branch `native-core`.

**Envelope:** `{"ok":true,"result":{...},"diag":{...}}` or `{"ok":false,"error":{"code","message"}}`. The error codes used are `invalid_options`, `audio_unreadable`, `audio_unsupported`, `audio_corrupt`, `model_load_failed`, `aborted`, `inference_failed`, `version_mismatch` and `internal`.

## Local results (Linux x86-64, Intel Core Ultra 7 155H, Ubuntu 24.04)

PHP FFI ran in Docker `ubuntu:24.04` with `php8.3-cli` (PHP 8.3.6, ext-ffi loaded, `ffi.enable=preload`, SAPI `cli`). The cdylib was loaded from `vendor/wsp/lib/`. The host's own PHP (a static-php-cli 8.5 build) **has no ext-ffi**: one more environment without it.

**1. Loading:** works. `wsp_info()` through FFI reports `whisper_version 1.9.6` and the kernel path `CPU : SSE3 SSSE3 AVX AVX2 F16C FMA BMI2 = 1 | REPACK = 1`. This is identical for FFI, the CLI and the Rust library, because all three use one static build.

**2. ABI:** works.
- **JSON:** options in and envelope out both work, and unknown option fields and bad files come back as typed errors.
- **Progress:** fires `0` and `100` on a short clip.
- **Abort:** whisper.cpp polls the abort callback about 30 times per 11 s clip, *always on the calling thread*: `offthread_progress = offthread_abort = 0` in every run. The ggml CPU backend calls the abort callback only from thread `ith == 0`, which is the caller when OpenMP is off.
- **Abort from PHP:** returning `true` stops the run on the first poll (`aborted`, `whisper_full rc=-3`). That took 1.2 s into a 3 min file, including decoding. The same model handle transcribes normally afterwards.

**3. Long-running worker:** 200 transcriptions in one `php` CLI process (`tiny`, `en_clean`, 4 threads), in four variants. RSS comes from `/proc/self/statm`; `php_mem` is `memory_get_usage()`.

| Variant | Callbacks passed | RSS at run 20 → run 200 | `php_mem` at start → end | Growth per job |
|---|---|---|---|---|
| `none` | `NULL` | 169 808 → 169 824 kB | 434 904 → 436 632 B | ~0 |
| `cdata` | closures converted **once** to C function pointers (struct slots), then the CData passed | 169 612 → 169 628 kB | 440 744 → 442 472 B | ~0 |
| `reuse` | the **same** PHP closure passed on every call | 169 680 → 169 748 kB | 435 376 → 500 176 B | ~330 B |
| `fresh` | a new closure for every call | 169 804 → 170 132 kB | 436 896 → 804 176 B | ~1.8 KB |

- **Result stability:** the result payload was identical across all 200 runs in every variant.
- **Finding:** PHP FFI allocates a callback trampoline *every time a closure is passed as a function pointer*, and frees it only at request end. In a queue worker the request never ends, so memory grows until the worker restarts. The amount is small but unbounded (about 330 MB per million jobs with `reuse`).
- **Fix:** convert the closures to C function pointers once per process, then pass the CData. It's flat and the callbacks still fire (6,400 calls).
- **Consequence:** this is a PHP SDK design rule, not an ABI failure. The ABI already takes `user_data`, so per-job state can travel through it or through PHP-side state.
- **Control:** the Rust library is flat too: 154 180 kB from run 80 to run 200.

**4. Identical output:** with `threads: 4` pinned and `language` auto, the `result` payload was byte-identical across all paths:

| Fixture | Rust library | CLI | FFI path | FFI buffer | FFI samples |
|---|---|---|---|---|---|
| `en_clean.wav` (16 kHz mono) | `3fbef7b5…` | same | same | same | same (f32 via ffmpeg) |
| `en_clean_44k_stereo.mp3` (44.1 kHz stereo, through mixdown and rubato) | `f962be9c…` | same | same | same | n/a |

- **Matches whisper-cli:** on `en_clean`, the spike gives the same text, segments and timings as the ticket-08 `whisper-cli` run of the `native` build with 4 threads and fallback (`0–7600`, `7600–10600`).
- **Gapless MP3:** the MP3 path decodes 796 samples more than the WAV (176 796 vs 176 000), and its transcript has one segment and no comma. That's most likely the MP3 encoder delay and padding (not checked further): Symphonia's `enable_gapless` is off by default. Turning gapless decoding on belongs in the spec; it is an audio-pipeline detail, not an architecture issue.

**5. Measured costs (x86-64 laptop, page cache warm):**

| | `base` | `large-v3-turbo` (f16) |
|---|---|---|
| Model load (`whisper_init`), 5 runs | 85–92 ms | 673–781 ms |
| `wsp load` whole-process wall time | 103–107 ms | 761–882 ms |
| CLI transcription of the 11 s clip, wall time / max RSS | 1.52 s / 237 MB | 33.1 s / 1.74 GB |

- **ISA baseline:** a `GGML_NATIVE=ON` whisper-cli (with OpenMP) on the same clip took 36.2 s with `large-v3-turbo`, so the static x86-64-v3 baseline costs nothing measurable here (a single sample).
- **Sizes:** `libwsp_native.so` is 5.15 MB and `wsp` is 5.19 MB, unstripped. The binaries depend on `libstdc++`, `libgcc_s`, `libm` and `libc` only; there's no libgomp.

**Octane `PHP_SAPI`** (settled in Docker):
- A Swoole 6 HTTP server (`phpswoole/swoole:php8.3`) and a RoadRunner 3.5 worker (`php worker.php` started by `rr`) both report `PHP_SAPI = cli`. So `auto` can choose FFI under Octane on Swoole and RoadRunner whenever ext-ffi is loaded.
- But the `phpswoole/swoole` image, built on the official `php` image, **has no ext-ffi**. The RoadRunner test on Ubuntu `php8.3-cli` did have it, with `ffi.enable=preload`.
- FrankenPHP's SAPI is `frankenphp`, not `cli` (from earlier research; not re-run here).

**Other findings:**
- **Version string:** whisper.cpp at tag `v1.9.6` reports `whisper_version() = "1.9.6-dev"` unless built with `-DWHISPER_BUILD_IS_DEV=OFF`, and the string never identifies a commit. The real pin is the source commit, asserted in `build.rs`. A load-time `whisper_version()` check only catches build mistakes, because the engine is linked statically.
- **No bindgen needed:** a 50-line C shim is all the "own pinned shim" requires. Rust declares about 12 scalar functions by hand, and no upstream struct crosses into Rust or into our ABI.
- **Build time:** a clean `cargo build --release` of the whole workspace, whisper.cpp included, takes 44 s on the laptop.

## CI results (3 targets)

Private scratch repo `whisper-determinism-scratch`, branch `native-core`, workflow [ci/native-core.yml](ci/native-core.yml):
- **macOS:** run `50472333344`, in [results/ci/](results/ci/).
- **Linux:** the rerun `50477931509`, in [results/ci2/](results/ci2/). In the first run, both Linux jobs hit the 60-minute timeout during the leak test (see *Thread oversubscription* below). The rerun ran the leak test at 2 threads and added a thread sweep.

| | Linux x86-64 | Linux arm64 | macOS arm64 |
|---|---|---|---|
| Runner CPU | AMD EPYC 9V74, 2 vCPU | Neoverse-V3, 2 vCPU | Apple M2 Pro (virtual), 5 cores |
| OS / libc | Ubuntu 24.04, glibc 2.39 | Ubuntu 24.04, glibc 2.39 | macOS 15.8 |
| PHP | 8.3.6 apt `php8.3-cli`, ext-ffi, `preload` | same | 8.6.0 Homebrew, ext-ffi, `preload` |
| Clean workspace build | 105 s | 69 s | 38 s |
| Kernel path (`wsp_info`) | AVX AVX2 F16C FMA BMI2 | NEON ARM_FMA FP16_VA DOTPROD | NEON ARM_FMA FP16_VA DOTPROD |
| 1. FFI loads the cdylib from `vendor/` | ✅ | ✅ | ✅ (no signing step needed) |
| 2. JSON, progress, abort from FFI | ✅ abort on the 1st poll; handle reusable | ✅ | ✅ |
| 3. 200 jobs in one process, `none` / `cdata` | flat (~1 B per job) | flat | flat |
| 3. … `reuse` / `fresh` closures | +318 / +1 838 B per job | +318 / +1 838 B per job | +350 / +1 870 B per job |
| 4. Rust = CLI = FFI path = FFI buffer = FFI samples | ✅ byte-identical | ✅ byte-identical | ✅ byte-identical |
| `en_clean` result hash | `3fbef7b5` | `3fbef7b5` | `59a9b197` |
| `en_clean_44k_stereo.mp3` result hash | `f962be9c` | `f962be9c` | `f962be9c` |
| 5. Load `base` / `large-v3-turbo` | 123–126 / 899–912 ms | 108–110 / 604–610 ms | 58–90 / 526–1 441 ms (first cold) |
| Size cdylib / CLI (unstripped) | 5.15 / 5.19 MB | 4.09 / 4.10 MB | 3.67 / 3.75 MB |
| Dynamic deps | libstdc++, libgcc_s, libm, libc | same | libc++, libSystem |

**Cross-target notes:**
- **Hashes across targets:**
  - Linux arm64 with the `armv8.2-a+dotprod+fp16` baseline gives the **same** bytes as x86-64 on both fixtures.
  - macOS arm64 gives the same text but segments `en_clean` differently: one segment, 0–11000 ms. **This is not an architecture effect:** macOS and Linux arm64 used the same `build.rs` branch, the same baseline and the same reported kernel flags. What differs is OS and toolchain (Apple clang 17 + libSystem vs GCC 13 + glibc).
  - The ticket-08 `linarm-native` whisper-cli build (`GGML_NATIVE=ON`) also gave one segment (0–11000), so on Linux arm64 the static baseline changed output compared with a native build. So the baselines are *not* shown to be output-neutral on arm64.
  - Within each target, every path is byte-identical, and that's the spike's claim. Goldens must be keyed by **target triple** (OS + arch + ISA baseline, and in effect the toolchain), not by architecture and CPU variant.
- **macOS signing:** Homebrew's `php` is **ad-hoc signed, with no hardened runtime and no team ID** (`flags=0x2(adhoc)`). The cdylib is `adhoc,linker-signed` straight out of `cargo`. `FFI::cdef` loaded it with no extra signing step. **Herd's PHP wasn't tested** (it can't run in CI, and testing it on a Mac was declined). It remains a gap: Herd's binary may carry a hardened runtime with library validation.
- **`FFI::new()` called statically is deprecated in PHP 8.6.** The harness was fixed to call `$ffi->new()`. The SDK must use the instance form.
- **Abort from PHP:** stops on the first poll: 3.3 s (x86 runner), 5.1 s (arm64 runner) and 0.75 s (macOS) into a 3-minute file, decoding included.

**Thread oversubscription.** On the 2-vCPU Linux runners (`base`, `en_clean`, 11 s of audio):

| threads | x86-64 infer | arm64 infer |
|---|---|---|
| 1 | 5.1 s | 16.7 s |
| 2 | 4.7 s | 8.5 s |
| 4 | 24.4 s | 32.6 s |
| 8 | 67.6 s | 67.4 s |

- **Slowdown:** with more threads than cores, inference is **about 4–14× slower** than with threads equal to cores, not merely no faster. On x86 that's 5.2× at 4 threads and 14× at 8; on arm64, 3.8× and 7.9×. Each point is one run on a shared runner.
- **Likely cause (inferred, not tested):** ggml's own thread pool spin-waits when OpenMP is off. OpenMP on wasn't run under oversubscription.
- **Text:** identical at every thread count here (f16).
- **Why the first run timed out:** the 4-thread leak test on 2 vCPUs.
- **Input for the runtime fog:** the thread default must never exceed the cores actually available. Upstream's `min(4, hardware_concurrency)` isn't enough under cgroup CPU quotas, or with several workers per host. `threads × workers ≤ cores` becomes a documented operational rule and a `whisper:doctor` check.

## Verdict against the decision rule

- **Native core builds for all 3 v1 targets:** yes, in 38–105 s from a clean checkout, with no bindgen or libclang.
- **Process path (CLI):** works on all 3 targets, with output identical to the Rust library.
- **FFI path:** works on all 3 targets (Linux apt PHP, Homebrew PHP). Callbacks work, and memory is flat **provided the SDK converts callback closures to C function pointers once per process**.

The architecture stands. No target needs to ship process-only on this evidence. Herd remains unverified; if Herd's PHP refuses the dylib, the existing rule applies (`auto` falls back to the process adapter).
