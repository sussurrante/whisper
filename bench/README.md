# bench/

The benchmark: how much **Package overhead** each language package and adapter add on top of the Native core, and sizing (real-time factor, load time, peak RSS, queue throughput) per model and target. Method: [#22](https://github.com/sussurrante/whisper/issues/22); tool: [#48](https://github.com/sussurrante/whisper/issues/48). It is a project tool, outside the Specification, and never a gate: nothing in conformance or the release pipeline reads it.

Use the glossary's words ([`CONTEXT.md`](../CONTEXT.md)): a **First transcription** loads its model (the load is in its time); a transcription on a **Loaded model** does not. Page-cache coldness is never measured: model files are read from a warm page cache, and the report says so.

## Published figures and indicative output

| | Indicative | Published |
|---|---|---|
| Command | `cargo xtask bench` (any flags) | `cargo xtask bench --publish --machine "<name>"` |
| Where | any machine, CI included | named, otherwise idle hardware, one per v1 target |
| Written to | `target/bench/<timestamp>/` (git-ignored) | `bench/results/<core version>/<target>/<date>.{jsonl,md}` |
| Report banner | **INDICATIVE: not for publication** | none |
| Repeats | any | median of at least 5, with min and max |
| May be quoted | never | yes, with its hardware and engine commit |

CI runs `cargo xtask bench --quick` on Linux x86-64 (the `bench-smoke` job) and keeps the output as an artifact. It proves the tool runs. Its numbers are never published.

The README may state only measured figures from `bench/results/`, each with its hardware and engine commit: a sizing table (RTF, load time and RSS per model and target) and one sentence giving the measured Package overhead per adapter against `whisper-cli`. No "fast" and no "faster than".

## What it measures

Package overhead = **host wall time − `core_ms`**, where `core_ms` is the core's own wall time from receiving the call to returning the envelope ([#22](https://github.com/sussurrante/whisper/issues/22) Q6). Under the process adapter it includes process start-up, a real cost of that adapter. `core_ms − (load_ms + decode_ms + inference_ms)` is reported as its own column. Under `ffi` the SDK loads the model itself before it calls the core, so the core sees a loaded model and `core_ms` excludes the load: the report subtracts the SDK's `load_ms` there, so the load is not counted as overhead. This refines #22 Q6's literal "wall − `core_ms`", and it slightly understates the `ffi` First-transcription overhead: the SDK's `load_ms` is an integer-truncated measurement (up to 1 ms), and the marshalling of the load call itself is subtracted with it.

| Per cell (adapter, mode, model, fixture, threads) | |
|---|---|
| host wall time, CPU time (user + system) | from outside each public call |
| `load_ms`, `decode_ms`, `inference_ms`, `core_ms` | the Diagnostics the core returned |
| Package overhead | wall − `core_ms` (see above) |
| RTF | wall ÷ the audio's duration, on a Loaded model |
| peak RSS | the largest resident set of the process that held the model over all its jobs (the table column is labelled "process peak so far", because `ru_maxrss` never falls; the per-model, per-adapter section is the figure to quote): `ru_maxrss` of the host under `library` and `ffi` (and the host's RSS before the load); of the child (`RUSAGE_CHILDREN`, `wait4` for `whisper-cli`) under `process` |
| queue throughput | W concurrent PHP workers × T threads, W × T = available cores (1×C, 2×C/2, 4×C/4; a shape that does not divide is dropped), `en_long_3m`, `base` and `large-v3-turbo`: audio hours transcribed per wall-clock hour over the window in which the workers ran together. Every repeat is an independent window (all workers start afresh, load, make a discarded call, then run one job together), so the figure is the median of at least 5 windows with min and max; the publish gate counts windows, not records |

The plan ([`plan.json`](plan.json)): models `tiny`, `base`, `small`, `large-v3-turbo`, `large-v3-turbo-q5_0`; fixtures `en_clean` (11 s, language forced), `en_long_3m` (180 s, forced), `it_30s` (no language set: the cost of detection) and an MP3 copy of `en_long_3m` (the built-in decoder; the external decoder is never measured); threads `min(4, available cores)` and all available cores; adapters `library`, `ffi`, `process` and `whisper-cli`. bucky and whisper-rs are not benchmarked.

**The baseline** is the engine's own `whisper-cli`, built from the same engine commit (`core/whisper-sys/engine.pin`), out of tree in `~/.cache/sussurrante-whisper/bench/`, with the ISA flags of the core's own build and the same pinned libomp, run as [ADR 0010](../docs/adr/0010-beam5-decoding-profile-pinned-explicitly.md) says: `-m <model> -f <audio> -t <threads> -l <lang|auto> -ng -fa -oj -np`, no decoding flag (its beam-5 default is the core's Decoding profile). Every record keeps the transcript text (the baseline's after the core's annotation filter of ADR 0007, a copy of its rule pinned to the core's source by a test), and the report flags any cell where the adapters (the baseline included) produced different text, ignoring case and punctuation: a comparison of different decodings is not like for like, and such a run is not publishable. Two rules shape that gate (2026-12-23). The three core adapters (`library`, `ffi`, `process`) must produce the same text (compared ignoring case, spacing and punctuation) on every cell, the MP3 cells included. On an encoded fixture (provenance `derived` in the records: the MP3 copy), `whisper-cli` is not required to agree: it decodes the MP3 itself and receives 16-bit samples that differ from the core's by rounding, so its decoding may diverge. Verified on `en_long_3m_mp3`: the core's decoded samples equal ffmpeg's within float noise (max absolute difference 1.2e-4, no offset, same length), but the 16-bit WAV the baseline's decoder or ffmpeg produces differs by 1 LSB in 2,765 of 2.88M samples; feeding the core's own s16 or f32 WAV to `whisper-cli` reproduces the core's text exactly, so the core is not at fault. The report states the difference per model and thread cell (word-level edit distance over the core's word count, words being runs of letters and digits, case ignored; a cell that matches is listed as identical) and does not compare the baseline's time with the core's on those cells (`not comparable`). On a WAV fixture any difference still refuses publication. This is how the bench asserts what ADR 0010 says it asserts: the CLI's empty initial prompt and the core's NULL one decode alike.

How a cell is timed:

- one process serves one model and one adapter, because `ru_maxrss` is a process-lifetime maximum;
- First transcription: `repeats` times, the model is released (or the process exec'd) and loaded again inside the timed call;
- Loaded model: one discarded call first (a model's first call rebuilds the beam-5 key-value cache and never shrinks it, ADR 0010), then `repeats` timed calls;
- the process adapter and `whisper-cli` load the model on every call, so every one of their calls is a First transcription; one discarded call first primes the binary and the model file in the page cache.

## Run it (indicative)

```sh
cargo xtask core fetch --model tiny      # engine, base model, jfk.wav, and the models you ask for
(cd php && composer install)
PHP=/usr/bin/php cargo xtask bench --quick
```

`PHP` must name a binary with ext-ffi for the `ffi` adapter (without it the adapter is skipped and listed under "Not measured"). Other cuts: `--model base --fixture en_clean --adapter ffi --repeats 3`, `--no-queue`, `--out <dir>`. The first run builds the core in release and `whisper-cli` (a few minutes); `cargo xtask bench --help` lists the flags. Fixtures or adapters that cannot be measured are reported under "Not measured", never silently dropped.

## Maintainer runbook: a published run

Published figures are the maintainer's: an agent never runs, signs off or commits them. One machine per v1 target (`linux-x86_64-v3`, `linux-arm64-v8.2`, `macos-arm64`); a target without one has no published numbers.

1. **Pick and name the hardware.** The name goes into every record and the report, so make it checkable: the machine and its CPU, e.g. `Hetzner AX42 (AMD Ryzen 7 PRO 8700GE)` or `MacBook Pro 14 (M3 Pro)`. The tool also records the CPU model, cores, the affinity mask as a list (`Cpus_allowed_list`), OS and kernel, the load average before the run, the host runtimes, the core version, the engine commit and every fixture's SHA-256 and provenance (a pinned one also its source URL, source SHA-256 and licence).
2. **Get the machine idle.** Nothing else running (no builds, no browser, no sync client, no CI runner, no desktop on a server); on a laptop, AC power and no thermal throttling; Linux: governor `performance`. The tool does its own heavy work first (the release build, hashing models, building `whisper-cli`), then waits up to 20 minutes for the one-minute load average to fall to 0.5 or less and refuses to start if it does not (check with `uptime`; the figure is recorded). To measure a smaller machine, pin it and the pin is recorded (and available cores follow it): `taskset -c 0-7 cargo xtask bench --publish ...` (not on macOS).
3. **Fetch what the plan needs:**
   ```sh
   cargo xtask core fetch --model tiny --model small --model large-v3-turbo --model large-v3-turbo-q5_0   # base is always fetched
   (cd php && composer install)
   ```
   ffmpeg must be installed (it cuts the two recordings and encodes the MP3 copy; the version is not recorded, and the external decoder is never measured).
4. **The two recordings are fetched for you**: `en_long_3m` (180 s of English) and `it_30s` (30 s of Italian) are cut from public-domain LibriVox recordings that `plan.json` pins by URL and SHA-256 ([FIXTURES.md](../spec/conformance/fixtures/FIXTURES.md) has the sources, the licence evidence and the checked date). The first run downloads about 16 MB from archive.org into `~/.cache/sussurrante-whisper/bench-fixtures/sources/`, refuses any file whose SHA-256 differs from the pin, and cuts the WAVs with ffmpeg (the plan records the WAV hash that ffmpeg 6.1.1 gives; another ffmpeg may differ, which is recorded as `matches_reference_wav` and is not an error). Their source URL, SHA-256, licence and WAV SHA-256 go into the records and the report. A file you put in `bench-fixtures/` by hand is ignored: to measure other audio, change the pin in `plan.json`. A published run refuses a fixture it cannot fetch, one that fails the format, length and speech-energy checks, and the synthetic stand-in an indicative run builds when `en_long_3m` cannot be fetched (`en_clean` repeated to 180 s).
5. **Run it, unattended** (several hours: five models, three in-process adapters, the baseline, two thread counts and the queue shapes, each five times):
   ```sh
   PHP=/usr/bin/php cargo xtask bench --publish --machine "<name>"
   ```
   `--publish` refuses `--quick`, `--model`, `--fixture`, `--adapter`, `--no-queue`, fewer than 5 repeats, a missing machine name, CI, and a busy machine; it needs ext-ffi. It writes `bench/results/<core version>/<target>/<date>.jsonl` and `.md` only if the records pass every check (named hardware, not indicative, at least 5 repeats per cell, one engine commit, core version, target and machine across all records, a `whisper-cli` baseline, no text disagreement (the baseline's text on an encoded fixture is measured and reported, not gated), no synthetic fixture, every pinned fixture with its source URL, source SHA-256 and licence), and never overwrites an earlier run.
6. **Read the report before committing.** No INDICATIVE banner, no "Text disagreement" line (the "Baseline text on encoded fixtures" lines are expected), nothing under "Not measured", the machine and the engine commit as expected. Regressions are judged by eye against the previous published run on the same machine: there is no automatic threshold.
7. **Commit the pair** on a branch, nothing else with it:
   ```sh
   git add bench/results/<core version>/<target>/<date>.jsonl bench/results/<core version>/<target>/<date>.md
   git commit -m "Publish benchmark figures: <name>, <target>, core <version> (#48)"
   ```
   Then tick the second Done-when box of [#48](https://github.com/sussurrante/whisper/issues/48) and, once every target you will publish is in, hand the files to the documentation ticket ([#49](https://github.com/sussurrante/whisper/issues/49)), which quotes them.

## Files

| Path | What |
|---|---|
| `plan.json` | the models, fixtures, thread settings, adapters and queue shapes of a published run |
| `src/`, `tests/` | the summariser (`bench` crate): reads records, groups them, computes median/min/max, Package overhead, RTF, throughput, the publishability checks, renders Markdown. Also `cli_baseline`, the `whisper-cli` runner. Engine-free. It is not the conformance comparator |
| `../core/reference-driver/src/bench.rs` | `reference_driver --bench`: the library adapter |
| `../php/tests/conformance/bench.php` | `driver.php --bench`: the `ffi` and `process` adapters, and queue workers |
| `../core/xtask/src/bench/` | `cargo xtask bench`: the plan, the fixtures, the host's facts, building `whisper-cli`, running everything, publishing |
| `results/` | published runs only: `0.0.0/linux-x86_64-v3/2026-12-23.{jsonl,md}` so far (see the note below); `linux-arm64-v8.2` and `macos-arm64` have none yet |

A bench mode is not a conformance run: both drivers (the core reference driver and the PHP driver) refuse `--bench` together with a conformance flag or input (`--bless`, `--seal`, `--check`, `--print-goldens-dir`, `--cases`, `--fixtures`, `--goldens-root`, `--mirror`, `--cache-roots`) and write no golden.

## Note on the published run of 2026-12-23

Run of 2026-12-23 (`linux-x86_64-v3`, Intel Core Ultra 7 155H, core 0.0.0, engine `96ec4d98`). The generated report and records are unedited; these points qualify them.

1. Peak RSS for `library` and `ffi` on `tiny`, `base`, `small` and `large-v3-turbo-q5_0` is a constant 1560 MiB shared by both hosts: an inherited high-water mark, not a measurement, so it must not be quoted. Use the `process` and `whisper-cli` rows. The `large-v3-turbo` `library` and `ffi` rows are upper bounds.
2. The machine ran under governor `powersave`, and the load during the run was not recorded (0.40 before it). Repeat spread rises after about hour 12, so treat the `large-v3-turbo-q5_0` `ffi`, `process` and `whisper-cli` cells as less certain.
3. `large-v3-turbo` on `en_long_3m` (WAV) is about 34% slower than on its MP3 and transcribes differently (the baseline too): its decode path is content-specific.
4. The 4x5 queue shape was dropped because 22 is not divisible by 4.
5. `whisper-cli` used more CPU time than the core at the same wall time on small models at 22 threads; the cause is not determined.

Follow-ups: measure the in-process peak RSS correctly; have the report list dropped queue shapes.

## Records

One JSON object per timed call (JSONL): `package`, `adapter`, `mode` (`first` or `loaded`), `model`, `model_sha256`, `fixture`, `fixture_sha256`, `duration_ms`, `threads` (asked for; the effective count is in `diag.threads`), `repeat`, `wall_ms`, `cpu_ms`, `peak_rss_kb`, `rss_before_load_kb`, `start_unix_ms`, `end_unix_ms`, `diag` (the core's Diagnostics; null for `whisper-cli`), `text`, `queue` (`workers`, `worker`) for queue workers, and `host`: `machine`, `indicative`, `ci`, `cpu_model`, `os`, `kernel`, `cores`, `affinity_cores`, `load1_before`, `runtime`, `target`, `core_version`, `engine_commit`, `fixtures`, `skipped`.

## Decisions #48 took where #22 was silent

- **Idle** is a one-minute load average of at most 0.5 ([`IDLE_LOAD1_MAX`](src/publish.rs)), read once, after the tool's own preparation has settled; the run is not watched afterwards.
- **Peak RSS** of a model is the largest `ru_maxrss` over all its jobs (the longest fixture, the most threads), in one process per model and adapter.
- **Discarded calls**: one per Loaded-model job, one per process/baseline job (above).
- **`en_long_3m` and `it_30s`** are cut from pinned public-domain recordings (sources, licences and checked date in FIXTURES.md). The anchor is the source's SHA-256; the WAV is checked without looking at a transcript (16 kHz mono 16-bit, exact length, speech-level energy in 90 % of one-second windows). Only fixtures a run measures, and what they derive from, are resolved, so `--quick` downloads nothing. An indicative run that cannot fetch `en_long_3m` stands in for it by repeating `en_clean`, labelled synthetic with the reason, and skips `it_30s`.
- **Under `ffi` the SDK's load is not Package overhead** (above).
- **`whisper-cli`'s libomp** is the newest `libomp-build` under the core's release build output; every `whisper-sys` build checks the same pinned tarballs, so the candidates are the same libomp 20.1.8.
- **The baseline's OpenMP** is the core's pinned libomp, found in the core's own release build output, so the baseline and the core run the same runtime. On macOS the baseline's build follows `build.rs`'s hand-passed flags and has not been run there yet.
- **`core_ms` is whole milliseconds**, so Package overhead has a resolution of about 1 ms; the report says so.
