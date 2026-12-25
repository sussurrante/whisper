# Operations guide

Sizing and running Whisper workers in production: the PHP SDK and the Laravel provider both point here. Every figure below comes from a measurement, and says where it was taken and on which engine version; two sets come from agent runs whose raw data is not committed, and say so. Where a figure has not been measured yet, this guide says so instead of estimating it.

**Where the figures come from.**

- **#37 measurements** ([`docs/measurements/37`](measurements/37/README.md)): the `kv-cache` CI job of run 50568124961, a GitHub Actions 4-vCPU Linux x86-64 runner (the CPU model is not recorded for this job; the same run's blocktime jobs report an AMD EPYC 7763), engine whisper.cpp v1.9.6 (`96ec4d98`), the beam-5 Decoding profile ([ADR 0010](adr/0010-beam5-decoding-profile-pinned-explicitly.md)), an 11 s clip, 4 threads, one sample per model. The RSS columns are the process's resident set read from `/proc` in kB and shown in MiB (1024² bytes); the cache sizes are as the engine logs them, in 10⁶-byte MB.
- **Package overhead, real-time factor, load time and queue throughput** come from the benchmark's published run ([`bench/README.md`](../bench/README.md)): figures for `linux-x86_64-v3` are published under `bench/results/0.0.0/linux-x86_64-v3/`, `linux-arm64-v8.2` and `macos-arm64` are still missing (they need their own machines). They are under [Time, load and overhead](#time-load-and-overhead); the benchmark's indicative output is never quoted.

## Worker sizing

A queue worker holds one **Loaded model** (under the FFI adapter) and runs one transcription at a time. Size a worker by the resident set of its model after its first call, which is what a worker settles at:

| model | RSS loaded MiB | RSS after first call MiB |
|---|---|---|
| tiny | 112 | 177 |
| base | 191 | 284 |
| small | 565 | 752 |
| medium | 1689 | 2076 |
| large-v3-turbo | 1624 | 1811 |
| large-v3 | 3308 | 3914 |

Those are the six unquantised models that were measured. **Quantised models** (including `large-v3-turbo-q5_0`), the `.en` models, `large-v1`, `large-v2` and custom models were **not measured**: no figure for them is quoted here, and `whisper:doctor` does not compare them.

The first call is the one that grows. Beam-5 decoding allocates its self-attention key-value cache at 7x the size the engine logs at load (5 decoders plus 2, as in `whisper_full_with_state`); the load-time cache is freed and the second call allocates none. The measured allocations:

| model | self at load (1x) MB | self after first call (7x) MB | cross MB |
|---|---|---|---|
| tiny | 3.15 | 22.02 | 9.44 |
| base | 6.29 | 44.04 | 18.87 |
| small | 18.87 | 132.12 | 56.62 |
| medium | 50.33 | 352.32 | 150.99 |
| large-v3-turbo | 10.49 | 73.40 | 31.46 |
| large-v3 | 83.89 | 587.20 | 251.66 |

The resident growth on the first call is larger than the cache alone (the mel and the compute scratch are in it), so size workers by the RSS table above, not by this one. The RSS figures are one sample each on a shared runner.

**Audio length adds to a worker's peak.** The shipped Native core has no measured figure for megabytes per hour of audio: the benchmark's published run does not give one ([`bench/README.md`](../bench/README.md)), so none is quoted. The only measurement there is, is from a throwaway prototype of the decoder (it held the whole decoded audio in memory), not from the shipped core: on an Intel Core Ultra 7 155H, 4 E-core threads, whisper.cpp v1.9.6 (engine commit not recorded in the prototype), with other load on the machine, its peak grew by about 530 MB per hour of 16 kHz mono WAV and about 826 MB per hour of 44.1 kHz stereo MP3, one run each ([`docs/planning/prototypes/runtime/README.md`](planning/prototypes/runtime/README.md)). Treat both as an upper bound to plan with, not as the shipped core's figure.

The process adapter loads the model in every job's own process, so a job's resident set is the model's plus the audio's, and nothing is held between jobs.

## Time, load and overhead

From the benchmark's published run ([`bench/results/0.0.0/linux-x86_64-v3/`](../bench/results/0.0.0/linux-x86_64-v3/), 2026-12-23): Intel Core Ultra 7 155H (a hybrid laptop CPU, 22 cores), Linux x86-64, governor `powersave`, Native core 0.0.0, engine whisper.cpp v1.9.6 (`96ec4d98`), median of 5. **One machine, one target:** read [`bench/README.md`](../bench/README.md) before relying on a number, and time your own audio. There are no figures for `linux-arm64-v8.2` or `macos-arm64`.

A 180 s English WAV on a Loaded model, 4 threads, FFI adapter:

| model | wall time s | real-time factor | load time ms |
|---|---|---|---|
| tiny | 8.7 | 0.05 | 57 |
| base | 14.3 | 0.08 | 90 |
| small | 40.3 | 0.22 | 224 |
| large-v3-turbo | 198 | 1.10 | 644 |
| large-v3-turbo-q5_0 | 218 | 1.21 | 259 |

The real-time factor is wall time divided by the audio's duration. It depends on the audio: in the same run, the MP3 copy of this recording took `large-v3-turbo` a real-time factor of 0.82.

**Package overhead** (host wall time minus the core's own time) was at most 2 ms at the median under the FFI and library adapters. Under the process adapter, which includes starting the process, the medians were 24 to 158 ms, growing with the model. The comparison with `whisper-cli` at the same engine commit is in the report.

**Peak RSS under the process adapter**, over the run's longest fixture and both thread settings: tiny 281, base 389, small 857, large-v3-turbo 1919, large-v3-turbo-q5_0 917 MiB. The report's FFI and library peaks for most models are a shared high-water mark, not a measurement, so none is quoted here.

## `threads × workers ≤ available cores`

**Available cores** are the cores a process may use after its affinity mask and container CPU quota; on macOS, the performance cores. Without a `threads` setting a transcription uses `min(4, available cores)`. An explicit `threads` above the available cores is honoured and adds the `threads_exceed_available_cores` warning to the Diagnostics.

Keep **threads × workers within the available cores of the host**, counting every worker that transcribes at once. Oversubscribing is the slow case ([ADR 0004](adr/0004-openmp-on-in-native-core.md)). Its size is not settled by the measurements: with 4 processes of 4 threads on 4 pinned cores, an OpenMP blocktime of 0 against the 200 ms default took a median 5.7 s against 7.4 s per call locally (3 rounds, a 22-core hybrid Intel machine, 200 ms ranged from 2.2 s to 10.7 s), and 9.0 s against 8.2 s in CI (5 rounds, a 4-vCPU GitHub Actions runner of the same type as the earlier runs, whose CPU model is not recorded for this run); both at whisper.cpp v1.9.6, both noisy ([#37](measurements/37/README.md)). Read no gain or loss into that; do not oversubscribe.

The OpenMP environment of the host can lower the thread count: `OMP_THREAD_LIMIT`, `KMP_ALL_THREADS`, `KMP_DEVICE_THREAD_LIMIT`, `OMP_DYNAMIC` and `OMP_MAX_ACTIVE_LEVELS` are honoured by the Native core, and the Diagnostics report the effective `threads`. `whisper:doctor` reads them from its own process only; a queue worker may have another environment.

Under Horizon, `threads` times the supervisor's worker count is what to compare with the cores. In the Laravel provider the `threads` setting is `whisper.threads` or a provider entry's `threads` ([Laravel README](https://github.com/sussurrante/whisper/blob/main/laravel/README.md)).

## Job timeouts, `retry_after` and the Timeout

Three clocks apply to a queued transcription, and they must nest:

1. **The Timeout** (the caller's limit on one transcription, `whisper.timeout` or `->timeout()`; none by default).
2. **The job's `timeout`** (the queue worker kills a job that runs longer).
3. **The queue connection's `retry_after`**, which must be **above** the job `timeout`. Otherwise the queue hands a job that is still running to a second worker.

Set the Timeout a little below the job `timeout`, so the transcription ends with the `timeout` outcome and the job can fail cleanly, rather than the worker being killed mid-call. `whisper:doctor --queue=<name>` warns when `retry_after` is not above the job timeout of a Horizon supervisor.

Transcription times are published for one `linux-x86_64-v3` machine only ([above](#time-load-and-overhead)), so no job timeout is recommended here. Time your own audio with `php artisan whisper:transcribe FILE -v`, which prints the Diagnostics, and set the job timeout from that with room to spare. `whisper:doctor` prints an info line about this for now; once the figures are published it will warn when a job timeout is short for the model (a minor release).

### How far a Timeout can overshoot

- **Process adapter:** a hard limit. At the Timeout the CLI and everything it started are killed (SIGKILL).
- **FFI adapter:** best effort. The Native core polls its Timeout (and the abort hook) before and after language pre-detection and passes its poll to `whisper_full`, but the engine asks only after a whole encoder pass and after each decoder step, never during one. So a Timeout can overshoot by up to one encoder pass. Model load and the whole-file mel computation (seconds for long audio) cannot be interrupted either. The gap is an upstream gap, in [the register](upstream.md) with its draft report.

Measured per model. **Only `base` and `large-v3-turbo` have a figure, and neither is from the shipped core on idle hardware.** The first row is an agent run on the named hardware whose raw output is not committed (only the draft quotes it); the others are from the throwaway prototype, whose raw data is under `docs/planning/prototypes/runtime/raw/`, with the engine commit not recorded:

| model | what was measured | hardware and engine |
|---|---|---|
| `base` | the gap between polls around the first encoder pass: 669 ms, then 609, 603 and 576 ms in three more runs | Intel Core Ultra 7 155H (22 logical cores), 4 threads, CPU only, **OpenMP off** (the shipped core runs with OpenMP on), other processes running; whisper.cpp v1.9.6 (`96ec4d98`) called directly, 2026-12-22, not committed data ([draft](https://github.com/sussurrante/whisper/blob/main/docs/upstream-drafts/whispercpp-abort-inside-encoder.md)) |
| `base` | the longest gap between polls: 1.5 to 1.8 s (n=2) | the same CPU, pinned to contended cores, a prototype core, whisper.cpp v1.9.6 (commit not recorded), 2026-12-19 ([prototype README](planning/prototypes/runtime/README.md)) |
| `large-v3-turbo` | the longest gap between polls: 37 to 45 s (n=2) | the same as the line above, so pessimistic; the machine was not idle |

For the other models there is **no measurement**: do not infer one. If a Timeout must be a hard limit, use `adapter: process`.

## Model choice

- The default is `base` (the registry's default model).
- Larger models are more accurate and cost memory (table above) and time. The record recommends `large-v3-turbo-q5_0` for production use ([#27](https://github.com/sussurrante/whisper/issues/27)), but it is a recommendation, not a result of measurement: in the published run it used less memory than `large-v3-turbo` and on the 180 s recording was slower at 4 threads and only slightly quicker at 22; accuracy was not measured. Check it on your own audio before relying on it.
- Language: pass `language` when you know it (it skips detection); `auto` detects and reports the **Detected language** with its probability.
- A model per queue: a worker that swaps models reloads each time, and the Laravel provider logs the swap once.
- A `.en` model is for English only.

## The window between hash check and load

The Native core is verified against the embedded pin file before each load or exec. On Linux the library is hashed through an open file descriptor and loaded from `/proc/self/fd/N`, so replacing it by name after the check changes nothing. A write into the same inode between the check and the load, by someone who can already write to the cache directory, is not closed; where `/proc/self/fd` is absent (macOS) the plain path is loaded and a replacement in that window is possible. The process adapter hashes every pinned file once per worker and compares identity before each job. **The cache directory is the trust boundary: keep it writable only by the user that runs PHP.** The details, per adapter, are in the [support matrix](https://github.com/sussurrante/whisper/blob/main/docs/support-matrix.md).

## Verifying a download with `gh attestation verify`

The SDK checks the SHA-256 of the Native core against the pin file embedded in the package, and of every model against the registry, before it uses them. It does not call `gh`. To check where a release's archives and its `core-pin.json` were built, use GitHub's attestation check on a file you downloaded from the Release:

```sh
gh attestation verify <file> --repo sussurrante/whisper --source-ref refs/tags/core-v<version>
```

Pinning `--source-ref` to the release tag matters: a plain `--repo` check also accepts a throwaway build from a dry run ([`docs/releasing.md`](releasing.md#attestations)).

## Known gaps that affect operations

- The **host's libm** can change a Transcript: the same Native core binary gave other language probabilities on glibc 2.28 than on 2.39 and, on Linux arm64, other text in some fixtures ([ADR 0005](adr/0005-v1-targets.md): decided, the v1 promise is byte-identical within one target, core version and libm; the goldens are those of glibc 2.39). Do not compare Transcripts across hosts with different C libraries byte for byte.
- On macOS, a **forked child** that uses the Native core completed, and a child forked after the parent had already run a transcription ran about 7× slower on one 3-core `macos-15` runner (#38's probe); `KMP_BLOCKTIME=0` for the whole process removed it in that run; forking before the first use of the Native core is expected to avoid it but is not measured. Slowness was observed on macOS only; Linux fork timing was not measured ([ADR 0004](adr/0004-openmp-on-in-native-core.md): accepted for v1, documented). Queue workers that fork per job are the case to watch.
- The rest are in the [upstream gap register](upstream.md).
