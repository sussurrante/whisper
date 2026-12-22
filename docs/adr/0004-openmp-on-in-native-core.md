---
status: accepted (2026-12-19, ticket 16). The runtime linkage was settled in ticket 17: static LLVM libomp on every target. Verified on all three targets in #38 (amendment at the end).
---

# The Native core is built with OpenMP on, with a static LLVM libomp inside it

The spike built whisper.cpp with OpenMP off, so it wouldn't have to ship libgomp. Measured afterwards, ggml's own thread pool collapses when threads exceed available cores. On 2 cores, `base` went from 2.1 s at 2 threads to 27 s at 4 and 174 s at 16. Four workers × 4 threads on 4 cores took 66 s, against 4.4 s with OpenMP on. That's the most common Laravel misconfiguration (default threads times several queue workers), and no single process can detect it, because it can't see its sibling workers. With OpenMP on the penalty is at most 8%, and output is byte-identical to OpenMP off (ticket 08).

So the Native core enables OpenMP and ships its runtime inside the package, never relying on a system copy. The runtime is **LLVM's libomp, built from a pinned LLVM release and linked statically** into the cdylib and the CLI. Its objects are merged into the prebuilt static whisper.cpp archive, so the Rust crate gets it with no extra `.so`. The cdylib exports no omp, kmp or GOMP symbols, because the version script Rust applies to cdylibs hides them. The spike proposed `KMP_BLOCKTIME=0` on the core's own runtime; #37 measured it and did not keep it (see Consequences). Licence: Apache-2.0 with LLVM exception, with the notice in every package.

Evidence from the OpenMP spike ([prototypes/openmp/](../planning/prototypes/openmp/README.md), Linux x86-64):
- **Output:** byte-identical to OpenMP off across the Rust library, the CLI and FFI.
- **Callbacks:** fire only on the calling thread.
- **SIGALRM:** a PHP handler runs at the next abort poll during an FFI call.
- **Fork:** a `pcntl_fork` child that transcribes completes.
- **imagick/libgomp:** coexists in the same process with no conflict.
- **Oversubscription:** 4 × 4 threads on 4 pinned cores take 7.8 s, and 5.8 s with blocktime 0. OpenMP off takes 57 s.
- **glibc:** the floor doesn't rise.

## Considered options

- **GNU libgomp, static:** impossible in a shared object (the distro `libgomp.a` has TLS relocations that aren't PIC).
- **GNU libgomp, vendored** with a renamed soname and an `$ORIGIN` rpath: it works, but a forked child that uses OpenMP hangs.
- **OpenMP off, every thread count clamped to available cores:** fixes oversubscription inside one process but not across workers, and leaves that case about 10× slower. It stays the fallback for a target where static libomp can't be built.
- **Patching ggml's barrier to yield:** a patch carried against the pinned engine, against "upstream first".
- **Relying on the system OpenMP runtime:** brings back a system-library dependency (libgomp absent from slim images, no libomp on stock macOS) that the v1 bar rules out.

## Consequences

- Release requirements for Linux arm64 and macOS arm64, which the spike didn't run:
  - static libomp builds (on macOS with Apple clang, which ships no OpenMP runtime);
  - output is byte-identical to OpenMP off;
  - callbacks fire on the calling thread;
  - SIGALRM is handled at the next abort poll;
  - a forked child completes.

  A target that fails falls back to OpenMP off.
- **Blocktime (#37, measured):** blocktime 0 had to cost a single process at most 5 %. On the CI runner (4 vCPUs) it cost 5.3 %, 4.9 %, 5.2 % and (on a faster runner) 2.2 % in four runs, so the default came back: the core sets nothing, and libomp's own default applies (200 ms; LLVM's libomp makes it 0 on a hybrid P/E-core CPU). Locally on pinned P cores it was 2.3 % *faster*, so the answer depends on the machine. `base` with 4 threads on 4 vCPUs is the worst case for blocktime 0 (the most short parallel regions per second of audio), so larger models likely cost less; only `base` was measured. The trade-off: with several processes sharing the cores, 0 helps (spike: 4 x 4 threads on 4 cores, 7.8 s against 5.8 s; #37 local: 7.4 s against 5.7 s, noisy; the CI sample went the other way, 9.0 s against 8.2 s, so the gain is unsettled), and an operator who oversubscribes on purpose can set `KMP_BLOCKTIME=0` in the environment, which the core's embedded runtime reads and honours. The core still initialises the runtime at engine start-up through its own API (`wsp_shim_openmp_init`, never `setenv`), and `BLOCKTIME_MS` in `whisper-core/src/engine.rs` is the one constant to change to set 0 again. Data: [docs/measurements/37/](../measurements/37/README.md).
- **Built** (#37): LLVM 20.1.8, from the `openmp-` and `cmake-` release tarballs (SHA-256 pinned in `core/whisper-sys/libomp.pin`, verified on every build), as a standalone build with the host gcc, static and PIC. The prototype's two gcc workarounds weren't needed. ggml is compiled with GCC's `-fopenmp` and calls the GOMP entry points that libomp provides; `build.rs` merges libomp's objects with whisper.cpp and ggml into one archive with an `ar` script. `SUSSURRANTE_WHISPER_OPENMP=off` at build time builds without OpenMP (the fallback, and the "off" side of the identity test). Tests: no `omp`, `kmp` or `GOMP` symbol in `nm -D` of the CLI and the cdylib, no libgomp, libomp or libatomic in NEEDED, the Transcripts byte-identical to OpenMP off (`base` and `tiny`, 4 fixtures, 1, 2, 4 and 8 threads), and the 39 conformance cases unchanged against the existing goldens. Linux x86-64 only so far; the other targets are still release requirements (above).
- **The host's OpenMP environment (#37):** our embedded libomp reads `KMP_*` and `OMP_*` from the process environment at initialisation, like any libomp. Output-neutral settings (blocktime, wait policy) simply apply. `OMP_THREAD_LIMIT`, `KMP_ALL_THREADS` and `KMP_DEVICE_THREAD_LIMIT` cap the team, which changes the Transcript (it follows the team that ran: `language_probability` 0.958841 with one thread, 0.958845 with four on `jfk.wav`). They can't be overridden for the thread that initialises the runtime (they are fixed then, and `kmp_set_defaults` comes too late), so the core measures the team it gets (`engine::effective_threads`) and Diagnostics report that count, as the spec's "effective thread count" says. With `OMP_DYNAMIC=true` the runtime may grant a different team later, so the probe is a sample, not a guarantee. `KMP_SETTINGS`, `KMP_VERSION` and `OMP_DISPLAY_ENV` print to the host's stderr.
- **Known risk:** two *static* copies of libomp in one process (ours plus another library that embeds its own) crash with `OMP: Error #15`. The documented workaround is `KMP_DUPLICATE_LIB_OK=TRUE`, which produced identical output in the spike. #37 hit it in the CLI crate's own adapter tests (the library and the cdylib in one process): only that test binary sets the variable, for its own process (a constructor that runs before `main`), and removes it from every process it starts. The SDK never sets it on its own. Two versions of our package can't meet in one process under Composer. libgomp (imagick) and shared `libomp.so` coexist with no error.
- The default thread count stays `min(4, available cores)`. `threads × workers ≤ available cores` is still documented and checked by `whisper:doctor`, now as a throughput rule rather than a cliff.

## Amendment (#38): the release requirements, per target

Every target keeps OpenMP on; none fell back to OpenMP off. CI runs the checks on the release-profile binaries of each target (`linux-release`, `macos-release` jobs in `.github/workflows/ci.yml`):

| Requirement | Linux x86-64 | Linux arm64 | macOS arm64 |
|---|---|---|---|
| Static libomp builds from the pinned LLVM 20.1.8 | gcc 14 in `manylinux_2_28` | gcc 14 in `manylinux_2_28` (aarch64) | Apple clang (Xcode 16.4), `-Xpreprocessor -fopenmp` (see `docs/upstream.md`) |
| Byte-identical to OpenMP off (`base` and `tiny`, 4 fixtures, 1/2/4/8 threads) | `openmp_on_gives_byte_identical_transcripts_to_openmp_off` | same test | same test |
| Callbacks on the calling thread | PHP FFI check + Rust cdylib test recording thread ids | same | same |
| SIGALRM handled at the next abort poll | `core/tests/openmp_checks.php` | same | same |
| A forked child completes with the parent's Transcript | same script | same | same (the child took about 20 s for a run of about 3 s in the parent: see below) |
| No omp/kmp/GOMP symbol exported or imported; no libomp, libgomp, libatomic NEEDED | `nm -D`, `readelf -d` | same | the export trie (`dyld_info -exports`) and `nm -u`; `otool -L` |

- **macOS fork (probed, `macos-15`, 3 cores, 4 threads requested; runs [50681021553](https://github.com/sussurrante/whisper/actions/runs/50681021553) and [50691322364](https://github.com/sussurrante/whisper/actions/runs/50691322364)).** The forked child completes and returns the parent's Transcript, but it is slow, and not only on its first run: it transcribed twice, 23.5 s and 23.2 s (20.3 s and 19.7 s in the next run), against 2.6 to 3.3 s in the parent. So this is **not a one-time start-up cost**, and it is **not a team of one thread**: Diagnostics `threads` was 4 in every child run (that number comes from a probe of the team size, so it shows the team forms, not how fast it runs).
  - **Cause shown by a controlled run:** with `KMP_BLOCKTIME=0` in the environment of the whole process the child is as fast as its parent (parent 2.7 s, child 2.8 s and 2.8 s). With `KMP_BLOCKTIME=200` the parent was slow too (21.2 s) and the child unchanged (about 20 s). So the child runs with libomp's 200 ms blocktime, and 200 ms of spinning with 4 threads on 3 cores is what costs the factor of 7; the parent has the macOS default of 0 ms. **Why the child falls back to 200 ms is inferred, not isolated:** libomp re-initialises in the child after `fork` and does not carry over the parent's default.
  - **Who sets `KMP_BLOCKTIME`?** Nothing of ours. `grep` finds it only in tests that read or set it for a child process, in a comment, and in `wsp_shim_openmp_init`, which calls `kmp_set_defaults("KMP_BLOCKTIME=<n>")` only for a non-negative blocktime (the core passes -1, so it never runs). The PHP script does not set it, and it was absent from the environment at the script's start (`kmp_blocktime_at_start: null` in run 50691322364). After the fork probe, PHP's `getenv` read `200` in the parent (`kmp_blocktime_after`), in the plain run too: so something in the process, most likely libomp itself, publishes it into the environment while the process runs. The earlier reading of "200" in run 50681021553 was that, not an inherited setting, and not set by the probe.
  - **ADR 0004's requirement holds** (the child completes with the parent's Transcript). Whether a forked child that is about 7 times slower on an oversubscribed macOS runner is acceptable for v1 was **the maintainer's decision, and it is decided: accepted** (see the decision below). The options were: accept it (a PHP worker forks rarely and the child is not on the hot path); OpenMP off on macOS (the ticket's fallback, **not** switched here); or a `pthread_atfork` child handler that calls `kmp_set_blocktime(0)` in the child. **Not implemented:** it would call into libomp's state right after `fork`, in a process that may hold other threads' locks, with the order of libomp's own atfork handler a guess; that is not trivially safe, and it would need its own test. The same probe on a machine with more cores than threads (`php core/tests/openmp_checks.php <dylib> <model> <audio> fork-only`) would show how much of the 7 times is the runner.
- **macOS blocktime.** libomp's own default blocktime on macOS arm64 is 0 ms (observed through `KMP_SETTINGS`), not 200 ms. The 5 % single-process measurement of #37 was on Linux x86-64 only and was not repeated on macOS, so the macOS default is whatever libomp does there.
- **OMP_DYNAMIC.** With `OMP_DYNAMIC=true` the runtime adapts the team to the machine's load, so no Transcript can be tied to the probe. #37's test held on x86-64 by luck and failed on a busy Linux arm64 runner; it now checks bounds for that variable only.
- **Static libstdc++ in every Linux build**, so a `libstdc++` is never NEEDED (the CLI and cdylib need only libc, libm, libgcc_s on Linux).

## Decision (2026-12-22): the macOS forked-child slowdown is accepted for v1

The maintainer accepted it, documented, not open. What was observed (#38's probe): a forked child that uses the Native core on macOS completes with the parent's Transcript; a child forked after the parent had already run a transcription ran about 7 times slower than its parent on one 3-core `macos-15` runner. `KMP_BLOCKTIME=0` for the whole process removed the slowdown in that run, and libomp's 200 ms blocktime in the child is the shown cause. Slowness was observed on macOS only; Linux fork timing was not measured (the Linux fork check only asserts that the child completes with the parent's Transcript). What v1 does about it:

- **Documented, not fixed.** [`operations.md`](../operations.md), the support matrix and the READMEs state the observation. Forking before the first use of the Native core is expected to avoid it but is not measured.
- **No `pthread_atfork` handler and no OpenMP-off fallback on macOS in v1.** Either is a core change, and any core change after the first release is a core minor with a drift report (hard rule 3), however small its effect on output is believed to be.
