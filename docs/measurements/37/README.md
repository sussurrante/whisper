# #37 measurements: libomp blocktime and the beam-5 KV caches

Raw outputs of two examples in `core/whisper-core/examples/`, run by the `openmp-blocktime` and `kv-cache` CI jobs (`.github/workflows/ci.yml`). Linux x86-64, whisper.cpp v1.9.6 (`96ec4d98`), LLVM libomp 20.1.8, the beam-5 Decoding profile (ADR 0010), `jfk.wav` (11 s), 4 threads. Models measured: `tiny`, `base`, `small`, `medium`, `large-v3-turbo`, `large-v3` (the unquantised ones; no quantised model was measured).

## KV caches (`kv-<model>.json`, from CI run 50568124961)

`kv_cache` reads the engine's own log line at load (the 1x self-attention cache) and records every allocation of 1 MB or more with an interposed `posix_memalign`. The first beam-5 call allocates one buffer of exactly 7x the 1x size, (5 decoders + 2) as in `whisper_full_with_state`, and frees the 1x one; the second call allocates none. `tests/kv_cache.rs` asserts this for `base`.

| model | self at load (1x) MB | self after first call (7x) MB | cross MB | pad MB | RSS loaded MiB | RSS after first call MiB | RSS growth on first call MiB |
|---|---|---|---|---|---|---|---|
| tiny | 3.15 | 22.02 | 9.44 | 2.36 | 112 | 177 | 65 |
| base | 6.29 | 44.04 | 18.87 | 3.15 | 191 | 284 | 93 |
| small | 18.87 | 132.12 | 56.62 | 4.72 | 565 | 752 | 186 |
| medium | 50.33 | 352.32 | 150.99 | 6.29 | 1689 | 2076 | 388 |
| large-v3-turbo | 10.49 | 73.40 | 31.46 | 7.86 | 1624 | 1811 | 187 |
| large-v3 | 83.89 | 587.20 | 251.66 | 7.86 | 3308 | 3914 | 607 |

One run per model on a shared 4-vCPU runner: the allocation sizes are exact and deterministic, the RSS columns are one sample each, in MiB (1024² bytes; read from `/proc` in kB; the cache sizes are the engine's own log, in 10⁶-byte MB). RSS growth on the first call includes more than the KV cache (the mel, compute scratch); `doctor` should size workers with the RSS columns. The estimates in ADR 0010 (44, 73, 590 MB) were right to within 0.5 %.

## Blocktime 0 against 200 ms (`blocktime-*.txt`)

Single process, `openmp_blocktime`: alternating fresh processes, one warm-up call and 3 timed calls each, median of `inference_ms`.

| where | blocktime 0 vs 200 ms |
|---|---|
| CI run 50568124961 (AMD EPYC 7763, 4 vCPUs) | +5.3 % |
| CI run 50568922127 (same) | +4.9 % |
| CI run 50570791889 (same) | +5.2 % |
| CI run 50606544401 (same runner type, a faster machine) | +2.2 % |
| local, 4 pinned P cores of a 22-core hybrid Intel (10 pairs) | -2.3 % |

The spread inside each CI run is small (1-2 %), but the runs differ: four samples, 2.2 to 5.3 %, three of them at 4.9-5.3 %. That is on the 5 % limit, not clearly under it, so ADR 0004's rule applies and the default is back (`base` with 4 threads on 4 vCPUs is the worst case, so larger models likely cost less; only `base` was measured); a maintainer who weighs the oversubscribed case more can set 0 again with one constant. Local and CI disagree; CI is the authority. Note that LLVM's libomp defaults to 0 on a hybrid CPU, so on such a machine "the default" is already 0 (an earlier local run compared 0 with 0 and measured noise of about 2-3 %; it isn't kept).

Oversubscribed (4 processes x 4 threads on 4 pinned cores, local, 3 rounds, noisy: 200 ms ranged 2.2 s to 10.7 s per call): blocktime 0 median 5.7 s, 200 ms median 7.4 s. See `blocktime-local-oversubscribed.txt`; CI (run 50606544401, `blocktime-ci-oversubscribed.txt`, 5 rounds) did **not** reproduce the benefit: blocktime 0 median 9.0 s against 8.2 s for 200 ms (+9 %), with 200 ms very spread (2.7 s to 17.8 s per call). So the oversubscription gain is unsettled: local and the spike say 0 helps, this CI sample says it doesn't.
