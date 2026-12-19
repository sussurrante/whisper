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
