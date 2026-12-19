# Runtime spike: oversubscription, abort latency, SIGALRM, memory

Throwaway. Measured 2026-12-19 on Intel Core Ultra 7 155H (6 P-cores with SMT = cpu 0-11, 8 E-cores = cpu 12-19, 2 LP-E = 20-21), 30 GB, whisper.cpp v1.9.6.
**The machine was not idle** (load avg ~5 at start, other users' `llm_render` jobs), and I ran several of my own measurements concurrently (see caveats). Raw data: `raw/`.

P-core physical cores used (one SMT thread each, siblings unused): **cpu 1,3** (2-core runs) and **1,3,6,8** (4-core runs). `cpu_capacity` is 1024 on every cpu, so P/E was taken from `lscpu -e` (MAXMHZ 4800/4500 vs 3800/2500) and `thread_siblings_list`.

## 1. Oversubscription (OpenMP on vs off)

Binaries: `determinism/build-release/bin/whisper-cli` (OMP on), `build-release-noomp/bin/whisper-cli` (OMP off). Model `base`, `-l en -nt -np`, stdout discarded.
Command: `taskset -c 1,3 whisper-cli -m models/ggml-base.bin -f <clip> -t N -l en -nt -np` (driver `bench1.py`, summary `summarize1.py`, rows in `raw/item1.jsonl`, rendered `raw/item1_summary.md`).
Wall = median (min–max) of n runs; CPU = user+sys from rusage.

### 1a. 2 cores (cpu 1,3), en_clean.wav (11 s), n=3 (noomp t=16: n=3, 169–175 s)

| threads | OMP on wall s | vs t=2 | OMP on, `OMP_WAIT_POLICY=passive` | vs t=2 | OMP off wall s | vs t=2 | OMP off CPU s (user+sys) |
|---|---|---|---|---|---|---|---|
| 1 | 3.52 (3.43–3.78) | 1.86× | 3.58 (3.47–3.58) | 1.71× | 3.50 (3.46–3.52) | 1.64× | 3.5 |
| 2 | 1.89 (1.83–1.90) | 1.00 | 2.09 (2.07–2.10) | 1.00 | 2.14 (2.12–2.77) | 1.00 | 3.9 |
| 4 | 1.74 (1.73–1.94) | 0.92× | 1.84 (1.83–1.92) | 0.88× | **27.35** (26.97–27.46) | **12.8×** | 54.1 |
| 8 | 1.95 (1.94–2.03) | 1.03× | 2.10 (1.94–2.51) | 1.00× | **73.71** (73.62–74.18) | **34.5×** | 147.0 |
| 16 | 2.05 (1.99–2.14) | 1.08× | 2.12 (2.05–2.14) | 1.01× | **173.78** (169.33–175.06) | **81×** | 347.1 |

- OMP on: no oversubscription penalty at all (≤8% at 16 threads on 2 cores). `OMP_WAIT_POLICY=passive` changed nothing material (±0.2 s, slightly slower at t=2/4).
- OMP off (ggml's own pool): catastrophic, roughly linear in thread count beyond cores. CPU time ≈ wall × 2 in every case (both cores 100% busy) while the useful work is ~3.5 CPU-s: threads burn CPU in barrier waits. This is consistent with spinning; I did not instrument the spin loop itself.
- Text output not checked here (determinism spike covers it).

### 1b. 2 cores, en_long_3m.wav (3 min), OMP on only, n=3 (**noisy: other jobs of mine were running; passive/noomp not completed**)

| threads | wall s | vs t=2 |
|---|---|---|
| 1 | 50.6 (48.3–53.1) | 1.33× |
| 2 | 38.1 (30.1–41.4) | 1.00 |
| 4 | 39.5 (31.6–40.4) | 1.04× |
| 8 | 30.1 (26.7–39.2) | 0.79× |
| 16 | 33.0 (30.2–33.0) | 0.87× |
| passive t=2 (n=1) | 23.5 | – |

Range is ±15–25% because of concurrent load, so only "no penalty from oversubscribing with OMP" is supported. **Not run (time cap):** 3-min OMP-off at any thread count (the 11 s data is the evidence; per-barrier cost should scale with length, not verified), 3-min passive except t=2.

### 1c. 4 cores (cpu 1,3,6,8), en_clean.wav, 8 and 16 threads (n=3; noomp t=4: n=2, t=8/16: n=2)

| threads | OMP on | OMP passive | OMP off | OMP off CPU/wall |
|---|---|---|---|---|
| 4 | 1.32 (1.32–1.32) n=2 | 1.29 (1.19–1.41) | 1.42 (1.15–1.70) | 3.37 |
| 8 | 1.26 (1.23–1.29) | 1.23 (1.21–1.24) | **28.2** (28.15–28.16) | 3.97 |
| 16 | 1.35 (1.34–1.35) | 1.34 (1.33–1.34) | **81.6** (80.7–82.4) | 3.98 |

(One omp t=4 run was killed by my own `pkill` and dropped; some early rows in this block were removed and re-run after I accidentally overlapped a 3-min job on cpu 1,3.)

### 1d. "N workers": 4 processes on the same 4 cores, en_clean.wav (11 s each), n=3; wall = time until all finish

| config | OMP on | OMP passive | OMP off |
|---|---|---|---|
| 1 process × 4 threads (reference) | 1.41 (1.39–1.59) | 1.48 (1.45–1.53) | 1.10 (1.07–1.94) |
| 4 procs × 1 thread | 4.30 (4.08–4.44) | 4.64 (4.36–4.76) | 3.74 (3.72–3.95) |
| 4 procs × 4 threads (16 threads / 4 cores) | 4.38 (4.32–4.47) | 4.63 (4.13–4.84) | **66.5** (63.3–67.8) |

Throughput note: 4 procs x 1 thread (4.3 s) ≈ 4 procs x 4 threads with OMP on (4.4 s) ≈ 4 sequential 1x4 runs (4 x 1.41 = 5.6 s; OMP off 4 x 1.10 = 4.4 s). With OMP off, 4 procs x 4 threads is ~15x slower (66.5 s).

### 1e. Does the ggml pool spin (OMP off)?
Direct evidence only from oversubscribed runs: user CPU ≈ wall × cores (CPU/wall = 1.98–2.00 at t≥4 on 2 cores; 3.97 on 4 cores at t=8/16), total CPU 54→347 s for the same 3.5 CPU-s of work. With threads ≤ cores no extra CPU is visible (t=2 on 2 cores: 3.9 s vs 3.5 s at t=1), but that case cannot distinguish spin from real work. I did not run a pure-idle/serial-phase test.

## 2. Abort latency (cdylib via dlopen, C driver `polls.c`, `item2.sh`, raw `raw/item2.jsonl`)

`libwsp_native.so` loaded with `dlopen`; abort/progress callbacks timestamp with CLOCK_MONOTONIC. 4 threads, en_long_3m.wav, taskset cpu 0,5,10,11 (two P-cores incl. SMT siblings, because the other P-cores were taken by item 1) - **slower than the idle-P-core numbers in the native-core README, with other load**. All callbacks arrive on the calling thread (`offthread_abort=0`, `offthread_progress=0`); the core answers worker-thread polls from a cached flag.

Polls seen by the host callback during a full run:

| model | runs | polls | decode_ms | first poll (after call start) | gap p50 | gap p95 | **max gap** | total |
|---|---|---|---|---|---|---|---|---|
| base | 3 | 737 in each run | 20 | 1.82 / 1.89 / 2.09 s | 6.8–7.5 ms | 195–231 ms | **1.48 / 1.53 / 1.63 s** (max incl. first poll: 1.84 s in the earlier killed run) | 30.7–41.8 s |
| large-v3-turbo (f16) | 1 full run **killed for time**; 2 partial runs | 53 polls in the 131 s partial run | – | 34.0 / 36.0 / 41.0 s | 18 ms | 172 ms | **37.5 s and 44.8 s** (two partials; one gap per encoder window) | – |

Interpretation of the data: the abort callback is **not** polled during audio decode/resample (a few ms to 20 ms for a 3-min WAV, not visible) nor during mel + the first encoder pass; the first poll arrives only after the first 30 s window encoder pass. Polls then come every ~7 ms (decoder token steps) with long silent gaps equal to the encoder pass of each following 30 s window (~1.5 s base, ~35-45 s large-v3-turbo here; the native-core README had 33 s for the whole 11 s clip on idle P-cores, i.e. the encoder cost is per window and independent of clip length). Progress callbacks: base 8 calls per 3 min (0,16,30,46,60,76,92,100 %); large 1-2 observed before kill.

Abort requested at T (flag set at T; latency = call return - T):

| model | when flag set | latency | n |
|---|---|---|---|
| base | 100 ms (during decode/mel/first encoder, before any poll) | 1.64 s, 1.70 s (= wait for first poll) | 2 |
| base | first poll + 1 s | 0.31 s, 0.60 s | 2 |
| base | first poll + 10 s | 0.69 s, 0.006 s | 2 |
| large-v3-turbo | 100 ms | 33.6 s (first poll at 33.7 s) | 1 |
| large-v3-turbo | first poll + 2 s | 35.6 s | 1 |
| large-v3-turbo | first poll + 60 s (mid-inference) | 29.9 s | 1 |

Worst-case abort latency ≈ max poll gap ≈ one encoder window pass: **≈1.5–1.8 s for base, ≈35–45 s for large-v3-turbo on 4 threads on this loaded 2-physical-core slice** (single-digit samples; on idle P-cores expect roughly 25-35 s for turbo based on the native-core README's 33 s/11 s-clip figure).
Aborted runs return error code `aborted` (`whisper_full rc=-3` before inference starts, `rc=-6` during).

## 3. SIGALRM during a FFI call (Docker `wsp-php-ffi` = ubuntu:24.04 + php8.3-cli 8.3.6, ext-ffi/pcntl/posix present, `--cpuset-cpus=12-19`)

`alarm.php` + `alarm.sh`; Laravel recipe `pcntl_async_signals(true); pcntl_signal(SIGALRM, fn() => posix_kill(getmypid(), SIGKILL)); pcntl_alarm(N)`, set just before `wsp_transcribe_path`. base, en_long_3m.wav, 2 threads on E-cores (slow: call takes ~44 s; first poll ~4 s). "log" handler variant records when the handler runs without killing. Raw: `raw/item3_*.txt`. n=1 each unless noted.

| case | alarm | observed |
|---|---|---|
| (a) NULL callbacks, log handler | 3 s | handler ran at +43.45 s, exactly when the FFI call returned |
| (a) NULL callbacks, kill handler | 3 s | process died at ~45.9 s (docker start→exit, after call finished). **Alarm is ignored during the FFI call** |
| (b) cdata callbacks (PHP closure returns false), log | 3 s | handler ran at +4.0 s (= first callback invocation) |
| (b) same, kill handler | 3 s | killed at 4.67 s and 4.48 s (n=2) after START |
| (b) same, log | 10 s | handler ran at +12.97 s, after 112 polls |
| (b) same, kill | 10 s | killed at 12.72 s |
| (c) abort cb throws on 5th poll | 3 s (log) | `PHP Warning: Uncaught RuntimeException` then **`PHP Fatal error: Throwing from FFI callbacks is not allowed`**, exit code 255, process ends at ~7.9 s; the surrounding `try/catch (Throwable)` did NOT catch it |
| (c') progress cb throws | 3 s (log) | same fatal, exit 255, at 4.4 s |

So: with callbacks the signal is delivered at the next PHP function entry inside a callback; kill lag = time until the next poll after the alarm (0.9 s late for alarm 3 s, ~2.7 s late for alarm 10 s with this base/E-core slice, each equal to a no-poll window such as an encoder pass). With NULL callbacks the timeout cannot fire until the call returns. The lag is bounded by the max poll gap from item 2 (for turbo: tens of seconds). Handler also does not run in the 0 s-before-first-poll period.
The fatal on throw happens inside a longjmp-style bailout through the Rust/C frames of the call; the process just exits (observed only exit code, not model state).

## 4. Memory

RSS via `/usr/bin/time -f %M` (peak) on the `wsp` CLI, 4 threads, taskset cpu 12-19 (E-cores), raw `raw/item4a.txt`, `raw/item4b_decode_only.txt`, `raw/item4d_*.txt`, `raw/item4c_lifecycle.txt`, `raw/item4e_buffers.txt`.

### 4a. Model alone vs 11 s clip (peak RSS kB, n=3; large n=3 load, n=2 transcribe)

| model | `wsp load` (model + state allocated, not yet used) | transcribe en_clean 11 s |
|---|---|---|
| tiny | 111 352–111 452 | 150 272–150 448 |
| base | 193 164–193 240 | 242 404–242 752 |
| base-q5_1 | not recorded separately | 156 284–157 240 |
| large-v3-turbo | 1 656 444–1 656 600 | 1 779 372–1 779 468 |

`wsp_shim_init` uses `whisper_init_from_file_with_params`, so the handle = context + default `whisper_state`. whisper.cpp logs (`raw/item4e_buffers.txt`, flash attn on):

| | model | kv self | kv cross | kv pad | compute conv/encode/cross/decode | state total (nominal) |
|---|---|---|---|---|---|---|
| base | 147.4 MB | 6.3 | 18.9 | 3.2 | 16.3/23.1/4.7/96.4 | ~169 MB |
| large-v3-turbo | 1623.9 MB | 10.5 | 31.5 | 7.9 | 36.2/55.4/9.3/99.1 | ~250 MB |

Measured RSS grows only +49 MB (base) / +123 MB (large) from load to after-first-transcribe, i.e. most of the nominal state buffers are untouched until used (lazy page commit); nominal sum over-states. Model ≈ 87 % (base: 147/193 at load) to 98 % (large) of load RSS.

### 4b. Long audio, base (decode+mel peak = VmHWM at the first abort poll; `polls 4 0` aborts at first poll), taskset 12-15

| input | VmHWM at first poll | VmRSS then |
|---|---|---|
| 16 kHz mono WAV 11 s | 237.7 MB | 237.7 |
| 16 kHz mono WAV 3 min | 253.7 | 242.9 |
| 16 kHz mono WAV 30 min | 477.5 | 293.6 |
| 16 kHz mono WAV 60 min | 758.8 | 349.9 |
| 44.1 kHz stereo MP3 11 s | 238.2 | 238.0 |
| 44.1 kHz stereo MP3 3 min | 254.1 | 243.3 |
| 44.1 kHz stereo MP3 60 min (128 kbps, 58 MB file) | **1038.8** | 350.3 |

Growth per audio-hour (peak): WAV 16 k ≈ (758.8−253.7)/57 min = **~530 MB/h** (30→60 min: 562 MB/h); MP3 44.1k stereo ≈ (1038.8−254.1)/57 min = **~826 MB/h**. Full-run peak (`/usr/bin/time`): WAV 30 min **503.6 MB** (wall 269 s), MP3 60 min **1 038.9 MB** (wall 1026 s, 4 E-core threads, n=1 each) i.e. the same as the decode peak, so for MP3 the peak is the decode phase. **60-min WAV full run not done** (time); its decode-phase peak is 758.8 MB and the 30-min full run exceeded decode-phase peak by only ~26 MB.

Reading `crates/core/src/audio.rs`: `decode` pushes every packet's mixed-down **mono at the source rate** into one `Vec<f32>` (`mono.push`, growth by doubling, no streaming); `resample` then needs the whole `mono` plus the output `Vec`; `Model::transcribe` keeps the resulting 16 kHz `Vec<f32>` for the whole call, and whisper.cpp builds the full mel (80 or 128 × frames f32, ≈115 MB/h for base). Arithmetic: 16 kHz f32 = 230 MB/h; 44.1 kHz mono f32 = 635 MB/h (+ the 230 MB output, + `Vec` doubling slack). That's consistent with the observed MP3 peak (WAV: PCM 230 + mel 115 + doubling slack ≈ 530; MP3: + the source-rate vector). After decode, RSS falls back to ~350 MB for both (source-rate buffer freed). So yes: the core holds source-rate PCM whole before resampling, and the audio-length component is ~0.5 GB/h (16 k) to ~0.8 GB/h (44.1 k stereo) of peak, above a ~230 MB base+state floor. Decode CPU wall: MP3 60 min ≈ 12.6 s to first poll vs WAV 60 min ≈ 11.1 s (includes the first encoder pass).

### 4c. Free and re-load in one process (`lifecycle.c`, dlopen of the cdylib, glibc malloc, cpu 16-19)

| step | RSS kB | VmHWM kB |
|---|---|---|
| after dlopen | 4 168 | 4 168 |
| loaded large-v3-turbo | 1 656 152 | 1 656 152 |
| after transcribe #1 / #2 | 1 778 908 / 1 781 828 | 1 781 828 |
| **after `wsp_model_free`** | **23 972** | 1 781 344 |
| loaded base | 196 740 | – |
| after transcribe #1 / #2 | 246 036 / 248 888 | – |
| after `wsp_model_free` | 46 624 | – |

Memory does return to the OS after free without any `malloc_trim` (large allocations are mmap'd). Residual ~20-40 MB after free (anon, not model-sized). A second complete run with `malloc_trim(0)` after each free (same file): residual drops to ~7 MB after the base free (RssAnon 1 MB), so the ~20-40 MB left without trim is allocator slack, not leaked model memory.

## Caveats
- Non-idle hybrid machine; my own jobs overlapped: items 2, 3, 4 ran while item 1 was in progress (different cpus, shared L3/power budget). Item 1 3-min rows and all of item 2 are the most affected. One accidental overlap of two bench stages was detected; affected rows were deleted and re-run (4-core block), 3-min t=1 reps may include ~1 min of overlap.
- Item 2/3/4 pinned to cpu 0,5,10,11 / E-cores 12-19 / E-cores, not to clean P-cores, so absolute times (esp. first-poll and encoder-pass gaps) are pessimistic vs. a idle P-core; the ratios (polls only after first encoder pass; one silent gap per window) should hold.
- Item 2 large-v3-turbo: 3 partial runs, n=1 per case, full run killed (time cap). Item 3: n=1 mostly, Docker on E-cores (call ≈44 s). Item 4 timing n=1 for long runs; RSS values repeat to <1 %.
- OMP-off wasn't run on 3-min clip; 60-min WAV full transcription wasn't run; `OMP_WAIT_POLICY` only tested with OMP build.
- Throw-in-callback: only the PHP-level outcome observed.
