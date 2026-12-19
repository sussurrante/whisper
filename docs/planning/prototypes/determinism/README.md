# Determinism of whisper.cpp v1.9.6 output: findings

Throwaway spike for the ticket [How deterministic is whisper.cpp output across threads, builds and CPUs?](https://github.com/sussurrante/whisper/issues/8). Run on 2026-12-18/19. Nothing here is meant for production.

## What was run

- **Engine:** whisper.cpp `v1.9.6` (`96ec4d98`), `whisper-cli` with `-l auto -ojf`.
- **Models:** `tiny`, `tiny-q5_1`, `base` and `base-q5_1`, all multilingual, from HF at commit `5359861c`, SHA-256 verified.
- **Fixtures:** 8 clips: clean, noisy and 3-minute English; Italian, German and Spanish; silence; synthetic music. See [FIXTURES.md](FIXTURES.md).
- **Decode modes:**
  - `strict`: greedy, T=0, `-nf`.
  - `fallback`: greedy with temperature fallback, which is the library default.
  - `beam`: the CLI default, beam 5 with fallback.
- **Builds on the x86-64 laptop** (Intel Core Ultra 7 155H: AVX2, AVX-VNNI, no AVX-512; Ubuntu 24.04, GCC 13.3):
  - `native` (`GGML_NATIVE=ON`);
  - upstream's release recipe (`GGML_BACKEND_DL=ON GGML_CPU_ALL_VARIANTS=ON`), run with only one CPU variant present to force `alderlake`, `haswell`, `sandybridge` (AVX-only) or `sse42`;
  - the release recipe with `GGML_OPENMP=OFF`;
  - `native` with flash attention off.
- **Cross-arch runs** on GitHub Actions (private throwaway repo, one workflow, [determinism.yml](ci/determinism.yml)):
  - **macOS 15, Apple M2 Pro:** CPU-only, plus Accelerate BLAS.
  - **Linux arm64, Neoverse-N2:** native only; the arm64 release recipe failed to build, see below.
  - **Linux x86-64, AMD EPYC 7763:** this laptop's release binaries, unmodified, plus a `-march=native` build compiled there.
- **Total:** 1,280 runs.
  - `run.py` runs the matrix and stores one JSON record per run in `results/<stage>/`.
  - `diff.py` compares runs; `table.py` builds the table below.

## Results

Each row varies one thing and holds everything else fixed: model, fixture, decode mode and, unless the row varies it, thread count. The strict and fallback modes are pooled. "Δ" columns are maxima. Segment Δ is measured only over the leading segments whose text matches.

| Varied (all else fixed) | prec | n | text exact | max WER | seg count eq | max seg Δ ms | token ids eq | max token Δ ms | max token Δp | lang eq | max lang-p Δ |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Repeat run (same binary, t4) | f16 | 64 | 64/64 | 0.000 | 64/64 | 0 | 64/64 | 0 | 0.0000 | 64/64 | 0.0000 |
| Repeat run (same binary, t4) | q5_1 | 64 | 64/64 | 0.000 | 64/64 | 0 | 64/64 | 0 | 0.0000 | 64/64 | 0.0000 |
| CPU vendor: Intel laptop → AMD EPYC, same binary, same t | f16 | 48 | 48/48 | 0.000 | 48/48 | 0 | 48/48 | 0 | 0.0000 | 48/48 | 0.0000 |
| CPU vendor: Intel laptop → AMD EPYC, same binary, same t | q5_1 | 48 | 48/48 | 0.000 | 48/48 | 0 | 48/48 | 0 | 0.0000 | 48/48 | 0.0000 |
| x86 compile route: -march=native vs release variants (alderlake, haswell), t4 | f16 | 80 | 80/80 | 0.000 | 80/80 | 0 | 80/80 | 0 | 0.0000 | 80/80 | 0.0000 |
| x86 compile route: -march=native vs release variants (alderlake, haswell), t4 | q5_1 | 80 | 80/80 | 0.000 | 80/80 | 0 | 80/80 | 0 | 0.0000 | 80/80 | 0.0000 |
| OpenMP → ggml thread pool (t4) | f16 | 32 | 32/32 | 0.000 | 32/32 | 0 | 32/32 | 0 | 0.0000 | 32/32 | 0.0000 |
| OpenMP → ggml thread pool (t4) | q5_1 | 32 | 32/32 | 0.000 | 32/32 | 0 | 32/32 | 0 | 0.0000 | 32/32 | 0.0000 |
| Thread count (1/2/8/16 vs 4), x86 | f16 | 128 | 128/128 | 0.000 | 128/128 | 0 | 128/128 | 320 | 0.0018 | 128/128 | 0.0000 |
| Thread count (1/2/8/16 vs 4), x86 | q5_1 | 128 | 94/128 | 0.170 | 112/128 | 80 | 92/128 | 510 | 0.0557 | 128/128 | 0.0020 |
| Thread count (1 vs 4), arm64 (macOS, Linux) | f16 | 32 | 32/32 | 0.000 | 31/32 | 0 | 31/32 | 40 | 0.0018 | 32/32 | 0.0001 |
| Thread count (1 vs 4), arm64 (macOS, Linux) | q5_1 | 32 | 24/32 | 0.091 | 29/32 | 120 | 21/32 | 1000 | 0.0667 | 32/32 | 0.0099 |
| Thread count (1 vs 4), beam search, x86 | f16 | 16 | 16/16 | 0.000 | 16/16 | 0 | 16/16 | 0 | 0.0002 | 16/16 | 0.0000 |
| Thread count (1 vs 4), beam search, x86 | q5_1 | 16 | 16/16 | 0.000 | 16/16 | 0 | 16/16 | 0 | 0.0000 | 16/16 | 0.0020 |
| Older ISA: AVX-only (sandybridge) / SSE4.2 vs AVX2, t4 | f16 | 64 | 64/64 | 0.000 | 64/64 | 0 | 64/64 | 320 | 0.0027 | 64/64 | 0.0001 |
| Older ISA: AVX-only (sandybridge) / SSE4.2 vs AVX2, t4 | q5_1 | 64 | 45/64 | 0.148 | 52/64 | 40 | 41/64 | 1000 | 0.0696 | 64/64 | 0.0057 |
| Flash attention off vs on (t4) | f16 | 32 | 32/32 | 0.000 | 32/32 | 0 | 32/32 | 320 | 0.0030 | 32/32 | 0.0000 |
| Flash attention off vs on (t4) | q5_1 | 32 | 22/32 | 0.083 | 28/32 | 40 | 22/32 | 1000 | 0.0385 | 32/32 | 0.0103 |
| Architecture: x86 AVX2 vs arm64 (macOS M2 Pro, Linux Neoverse-N2), same t | f16 | 96 | 96/96 | 0.000 | 91/96 | 0 | 91/96 | 40 | 0.0047 | 96/96 | 0.0001 |
| Architecture: x86 AVX2 vs arm64 (macOS M2 Pro, Linux Neoverse-N2), same t | q5_1 | 96 | 61/96 | 0.103 | 76/96 | 160 | 59/96 | 1000 | 0.1043 | 96/96 | 0.0093 |
| arm64 vs arm64: macOS M2 Pro vs Linux Neoverse-N2, same t | f16 | 48 | 48/48 | 0.000 | 47/48 | 0 | 47/48 | 40 | 0.0047 | 48/48 | 0.0001 |
| arm64 vs arm64: macOS M2 Pro vs Linux Neoverse-N2, same t | q5_1 | 48 | 36/48 | 0.092 | 41/48 | 280 | 34/48 | 1000 | 0.0944 | 48/48 | 0.0094 |
| macOS: Accelerate BLAS on vs off (t4) | f16 | 16 | 15/16 | 0.020 | 15/16 | 0 | 14/16 | 0 | 0.0027 | 16/16 | 0.0001 |
| macOS: Accelerate BLAS on vs off (t4) | q5_1 | 16 | 12/16 | 0.045 | 14/16 | 40 | 11/16 | 660 | 0.0505 | 16/16 | 0.0071 |

Beam-mode runs appear only in the beam row. In beam mode, sandybridge vs AVX2 changed f16 text once: a single comma, so WER 0.

**Reuse of one loaded context.**
- whisper-cli loads the model once (`examples/cli/cli.cpp:1097`) and runs every `-f` input through the same context (`:1130`), so one process given several inputs is the same pattern as a queue worker or Octane process.
- Setup: inputs interleaved as it, en_long, music, it, en_long, music, it; fallback mode; tiny-q5_1, base-q5_1 and tiny f16; 4 threads.
- Result: all 21 transcriptions were byte-identical to the fresh-process runs, language probability included.
- Evidence: [reuse-check/](reuse-check/).

**Text stability per fixture.** Each run is compared against the x86 native build, both at the same thread count and at 4 threads, across every build and platform; strict and fallback modes only. Cells count *comparisons*, not runs: a run at 4 threads is compared against the same baseline twice.

| Fixture | f16 identical | f16 max WER | q5_1 identical | q5_1 max WER |
|---|---|---|---|---|
| en_clean | 108/108 | 0 | 108/108 | 0 |
| es_30s | 108/108 | 0 | 108/108 | 0 |
| silence_20s | 108/108 | 0 | 108/108 | 0 |
| music_20s | 108/108 | 0 | 102/108 | 0 (`[Music]` vs `[MUSIC]`) |
| de_30s | 108/108 | 0 | 88/108 | 0.083 |
| en_noisy | 108/108 | 0 | 87/108 | 0.091 |
| en_long_3m | 106/108 | 0.020 (one Accelerate run, counted twice) | 42/108 | 0.022 |
| it_30s | 108/108 | 0 | 40/108 | 0.170 (a garbled transcript to begin with) |

**Decode mode and fallback.**
- **Strict vs fallback**, with everything else the same:
  - Text changed in 15/240 f16 pairs and 31/240 q5_1 pairs.
  - The worst case swapped one non-speech label: `(Bell)` vs `[Music]`.
  - Within fallback mode, the fallback count differed from the baseline in 4 of 288 comparisons: all base-q5_1 on German, with flash-attn off, SSE4.2, macOS and Linux arm64.
- **Beam vs greedy:** text differs in 13/16 configurations.
- **Fallback is reproducible.** In v1.9.6 the sampling RNG is re-seeded on every `whisper_full` call (`src/whisper.cpp:7084-7102`).
- **The fallback counter stays at zero in strict mode** (672/672 runs).

**Non-speech output.**
- Silence always gives `[BLANK_AUDIO]` (greedy) or `""` (beam).
- Synthetic music gives `[Music]`, `[MUSIC]` or `(Bell)`.
- The library default is `suppress_nst = false`.

## Conclusions

1. **The output is a pure function of a fixed set of inputs:** model file, decode parameters, thread count, flash-attn setting, BLAS setting, and the CPU kernel path that actually runs. Same inputs means byte-identical output, every field, every time. That includes repeated calls on one loaded context within a process.
   - The kernel path is not the CPU model.
     - All AVX2-class x86 paths gave identical output: `-march=native` on Intel and on AMD, and the `alderlake` and `haswell` release variants. AVX-VNNI made no difference.
     - Not measured: AVX-512 hosts (e.g. AWS c6i/c7i, Zen 4), where the release build would load `skylakex`, `icelake`, `zen4` or `sapphirerapids` instead.
     - The OpenMP vs ggml thread-pool choice also made no difference.
   - The output changes at:
     - an older ISA (AVX-only, SSE4.2);
     - a different architecture (arm64);
     - even between two arm64 CPUs (Apple M2 Pro vs Neoverse-N2);
     - flash-attn or Accelerate toggled.
2. **f16 models are robust; quantized models are not.**
   - **f16:** text was identical in every cross-configuration comparison except one: a single Accelerate run on macOS (WER 0.020). In beam mode there was also one comma difference.
   - **q5_1:** thread count alone changes text (WER up to 0.17), but only on audio the model is unsure of. It never changed clean English or Spanish.
3. **Language detection never changed.** The detected language was identical in every run, and its probability moved by at most 0.0103.
4. **Segmentation and token timing are fragile even when text matches.**
   - Segment counts differ across architectures, even for f16 (91/96). Example: base on `en_clean` gives 1 segment on macOS and 2 on x86, with the same text.
   - Aligned segment boundaries moved up to 160 ms between x86 and arm64, and up to 280 ms between the two arm64 platforms (q5_1).
   - Token timestamps moved up to 1,000 ms with identical tokens, and up to 320 ms for f16 tiny across thread counts.
5. **The library's default thread count depends on the machine:** `min(4, hardware_concurrency)` (`src/whisper.cpp:6099`). With quantized models, the same input can therefore give different text on a 2-core and a 4-core host.

## Side facts for other tickets

- **libgomp can be dropped at no cost to output:** OpenMP vs ggml thread pool was byte-identical. This feeds the "bundling libgomp vs building without OpenMP" fog.
- **The arm64 release recipe doesn't build with Ubuntu 24.04's GCC 13.3.** `GGML_CPU_ALL_VARIANTS=ON` fails because the `armv9.2_2` variant uses `-march=…+sme`, which GCC 13.3 rejects ("invalid feature modifier 'sme'"). A newer compiler or a reduced variant list would be needed; that remedy is untested.
- **x86 runtime CPU variants:** on CPUs where an AVX2-class variant (`haswell` or `alderlake`) is selected, Intel or AMD, the shipped multi-variant build produces exactly the same output as a native build. Pre-AVX2 variants drift. AVX-512 variants were not measured.
- **macOS needs a choice between CPU-only and Accelerate** for ggml's matmuls, because the outputs differ slightly.
- **Speed:** timings were taken under deliberate CPU contention and are not comparable. Performance was not measured.

## Not measured

- Linux arm64 release-recipe variants, because the build failed.
- x86 with AVX-512: neither host CPU has it, so the `skylakex`, `icelake`, `zen4` and `sapphirerapids` variants never ran.
- Windows, musl, GPU backends.
- `small` and larger models.
- q8_0 and q5_0 quantisations.
- Token-level DTW timestamps (`t_dtw` was off).
- Long audio beyond 3 minutes.
- Cross-language runs: everything went through `whisper-cli`, which sets some parameters itself (`-ojf` turns on `token_timestamps`). An SDK calling the C API directly must reproduce the full parameter struct to match.
- Language detection on clips without one dominant language. Music (top-1 p ≈ 0.23–0.33) was still stable, but there is no evidence for mixed-language speech.
