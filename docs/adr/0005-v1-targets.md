---
status: accepted (2026-12-19, ticket 17)
---

# v1 ships three targets: x86-64-v3 and armv8.2-a+dotprod+fp16 on glibc ≥ 2.28, and CPU-only macOS arm64

Goldens are keyed by target, and dropping a target strands its users. So the target list is the hardest-to-reverse part of the build, and v1 keeps it to three, each at one fixed ISA baseline:
- **Linux x86-64 at x86-64-v3** (label; features AVX, AVX2, FMA, F16C, BMI2);
- **Linux arm64 at `armv8.2-a+dotprod+fp16`**;
- **macOS arm64, CPU-only.**

The spike measured no speed loss for the static v3 baseline against a native build. Lower baselines are slower, and their quantized output drifts (ticket 08). Adding a lower target later is additive, while removing one would break users. Linux builds run in `manylinux_2_28`, which sets a glibc floor of 2.28, with libstdc++ linked statically (`libgcc_s` stays dynamic, because Rust std needs it). macOS builds with Accelerate off and a deployment target of 11.0.

## Considered options

- **x86-64-v2, alone or as a second x86-64 target:** reaches pre-Haswell CPUs, low-end Atom/Celeron and VMs with a generic CPU model (Proxmox's default `x86-64-v2-AES`), but it's slower and doubles builds and goldens. It's deferred until there's demand.
- **Plain `armv8-a` (NEON only):** would include Raspberry Pi 4/3 and Graviton 1, at the cost of speed and a different set of goldens.
- **Upstream's Ubuntu 22.04 build (glibc ≥ 2.34/2.35):** excludes RHEL 8, Debian 11 and Ubuntu 20.04, with no compensating benefit.
- **macOS with Accelerate:** faster BLAS, but Accelerate is a system library that changes with macOS updates. The same binary could then produce different bytes on different macOS versions, which breaks "byte-identical within a target".
- **Dynamic libstdc++:** ties the floor to the system `GLIBCXX` version, and can meet another libstdc++ already loaded into PHP (intl/ICU, imagick).

## Consequences

- Before loading or exec'ing the Native core, each language package resolves the target from OS, architecture, libc and CPU features, in code not compiled at the baseline. A host with no target, or a CPU below the baseline, gets a typed error (provisionally `platform_unsupported` / `cpu_unsupported`) instead of a loader failure or SIGILL. The Native core and CLI check again on their own. Neither error makes `auto` fall back to the process adapter.
- **Each target's ISA baseline is an explicit list of features; "x86-64-v3" is only a label.**
  - x86-64: AVX, AVX2, FMA, F16C, BMI2, as the spike built it, *not* `-march=x86-64-v3`, which would also allow BMI1, LZCNT and MOVBE and could move the goldens.
  - arm64: `armv8.2-a+dotprod+fp16`, checked through the Linux hwcaps (`asimddp`, `fphp`/`asimdhp`; confirm the names when building).
  - That single list drives the compiler flags, the PHP check on `/proc/cpuinfo`, the Rust self-check and the kernel path that `wsp_info` reports.
  - Only ggml is compiled at the baseline. The Rust crates are built without a raised `target-cpu`, because the self-check runs in them, and libomp is built at the default ISA, because its constructors run at `dlopen`.
- The static build contains no AVX-512 code, so AVX-512 hosts produce the same output as AVX2 hosts.
- CI enforces the Linux floor by symbol versions (max `GLIBC_` ≤ 2.28, and NEEDED holds only the libc family plus `libgcc_s`, which Rust std requires). A smoke test runs the bare CLI in `almalinux:8`.
- macOS binaries are stripped, then ad-hoc re-signed. There's no Developer ID signing or notarisation: Composer and curl downloads aren't quarantined, and Developer ID signing wouldn't satisfy a hardened host's library validation anyway.
- Excluded and listed as unsupported: Raspberry Pi 4/3, Graviton 1, pre-AVX2 x86, musl/Alpine, Windows, Intel Macs.

## Amendments (#38, Linux arm64 and macOS arm64 built)

- **Target ids** (the key of goldens, core archives and `info`): `linux-x86_64-v3`, `linux-arm64-v8.2`, `macos-arm64`. The table lives in one file, `core/whisper-sys/src/isa.rs`, which `build.rs` includes and `whisper-core` re-exports; it holds each target's feature list and, for arm64, the one `-march` value.
- **macOS is compiled at the same explicit arm64 baseline as Linux arm64** (`-march=armv8.2-a+dotprod+fp16`, through ggml's `GGML_CPU_ARM_ARCH`), not at Apple clang's default for the runner. Every Apple Silicon Mac meets it, and the kernels (and so the goldens) cannot move with a compiler or runner change. The macOS self-check is therefore a no-op that still reports the list.
- **The self-check** (`whisper-core/src/cpu.rs`) runs before any ggml call. On Linux x86-64 it uses CPUID (`is_x86_feature_detected!`), on Linux arm64 the `AT_HWCAP` bits (`dotprod` is `asimddp`; `fp16` is `fphp` and `asimdhp`). Below the baseline `Model::load` is `cpu_unsupported` naming the missing features, and `info` still answers: `isa_features`, `missing_features`, and `kernel_path: null` (ggml's report would be a SIGILL). `SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES=<names>` makes the core treat those baseline features as absent. It can only remove features, so it is safe in production, and it lets tests exercise the refusal on a CPU that meets the baseline.
- **Linux builds link libstdc++ statically** in every build (not only in `manylinux_2_28`): `build.rs` links the compiler's `libstdc++.a`, and CI tests that no `libstdc++` is NEEDED.
- **macOS builds** set the deployment target 11.0 (`MACOSX_DEPLOYMENT_TARGET`, `CMAKE_OSX_DEPLOYMENT_TARGET`), `arm64` only, Accelerate and Metal off. libomp is built first, ggml is compiled with Apple clang's `-Xpreprocessor -fopenmp` against its `omp.h`, and the archives are merged with `libtool -static`. The CLI exports only `__mh_execute_header` (ld64 would otherwise export libomp's globals).
- **CI runners.** `ubuntu-24.04` and `ubuntu-24.04-arm` (hosted arm64 runners are available to this repository), and `macos-15`: `macos-14`, named in this ADR's ticket, is not offered to this repository's runners any more ("the configuration 'macos-14-arm64-us-default' is not supported"). Other macOS versions stay unverified.
- **Cross-target differences (the new targets' sanity diff, #38).** "Results are byte-identical within a target and may differ across targets" held: of the 13 goldens (compared with a throwaway script, bytes then fields, not with `conformance::tolerance` as `spec/conformance.md` prescribes for a new target's sanity diff), Linux arm64 differs from Linux x86-64 in 8 and macOS arm64 differs from Linux x86-64 in 8; Linux arm64 and macOS arm64 differ from each other in 7. What differs:
  - `language_probability` in the 4th to 6th significant digit (e.g. `en_clean`: 0.9588451 on x86-64, 0.958824 on Linux arm64, 0.9588419 on macOS arm64), in 7 goldens on each pair: floating-point differences in the softmax.
  - The text of `jfk.wav` with `base`: x86-64 writes "And so, my fellow Americans, ask not…", both arm64 targets "And so my fellow Americans, ask not…" (the comma after "so" is missing). The words, segment boundaries and the rest are the same. This is the engine's output on another instruction set, not something the core does; it is why goldens are per target.
  - Linux arm64 and macOS arm64 agree on the text and segments everywhere; they differ only in probabilities.
  - Five goldens are byte-identical across all three targets: the short-audio ones, `zero_length`, `annotation_dropped_silence_lang_en` and `flac_44k_stereo_lang_en` (a forced language has no probability). `silence_5s` differs in its probability only.
- **The encoded fixtures** (`tone_44k_stereo.mp3/.ogg/.m4a`, ...) were made with ffmpeg 6.1.1 on x86-64; the same package on arm64 encodes other bytes, so the re-encode check (`the_encoded_fixtures_are_what_the_pinned_ffmpeg_makes`) runs on x86-64 only. The committed files are what every target decodes. macOS uses Homebrew's current ffmpeg for the External decoder cases, which are judged under their tolerance classes.
- **What ran where.** Each target's goldens were blessed, and conformance `--check` runs, on the native build (dev profile) of that target's runner. On both Linux targets the release driver built in `manylinux_2_28` is also judged against the same goldens (byte for byte, on a host with ffmpeg). macOS conformance was not run on the stripped, re-signed release artefacts: "conformance on the exact release artefacts" is #40's.
- **Open finding: the Transcript depends on the host's libm, not only on the target** (#38, run [50641103895](https://github.com/sussurrante/whisper/actions/runs/50641103895), step "Same reference driver, glibc 2.28 against the runner's glibc"). The same release `reference_driver` binary, built once in `manylinux_2_28`, was run on the Ubuntu 24.04 runner (glibc 2.39) and in `almalinux:8` (glibc 2.28), same CPU, same cases (19 cases ran in both):
  - **Linux x86-64:** 7 of 19 Transcripts differ, in `language_probability` only (e.g. `en_clean` 0.9588451 on glibc 2.39, 0.9588358 on 2.28). The text and segments are the same.
  - **Linux arm64:** 8 of 19 differ: `language_probability` in 6, and in `en_clean`, `en_clean_lang_en` and `samples_en_clean` the **text** too: on glibc 2.39 "And so my fellow Americans, ask not…" (the arm64 goldens), on glibc 2.28 "And so, my fellow Americans, ask not…", the same text the x86-64 goldens have.
  - So "byte-identical within a target" holds only for a given libm: the goldens were blessed on glibc 2.39 (Ubuntu 24.04), and a RHEL 8 host (glibc 2.28) running the same binary gets other probabilities and, on arm64, in one fixture other text. This also means part of the cross-target differences above is the libm of the runner, not the instruction set. The first attempt to judge a debug driver inside the manylinux container (glibc 2.28) had five goldens differ for the same reason. This is not resolved here: libm can't be linked statically into the shared library, and fixing it (computing the language softmax without libm, or stating the libm in the target) changes output and needs a core minor with a drift report (hard rule 3). For the maintainer to decide; see the report of #38.
