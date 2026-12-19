# OpenMP spike: findings

Throwaway fact-finding spike for [ADR 0004](../../../adr/0004-openmp-on-in-native-core.md) (OpenMP on in the Native core, runtime shipped inside the package). Run on 2026-12-19. Copy of [../native-core/](../native-core/) (whisper.cpp **v1.9.6**, `96ec4d98`); nothing pushed, no remote or CI touched. Facts only; no recommendation is made here.

## What was built

All variants use one toolchain and the same flags as the native-core spike (static whisper.cpp, `GGML_NATIVE=OFF`, `GGML_BACKEND_DL=OFF`, x86-64-v3 baseline), on Ubuntu 24.04, GCC 13.3, rustc 1.100.1 (Rust links with rust-lld).

The only source change is in [crates/whisper-sys/build.rs](crates/whisper-sys/build.rs): `WSP_OPENMP=off|libomp|gomp|gomp-static` (+ `WSP_LIBOMP_DIR`, `WSP_STATIC_CXX`). GCC always compiles ggml with `-fopenmp` when `GGML_OPENMP=ON`, so the objects call `GOMP_*`; what differs is the runtime linked afterwards.

| Variant | `WSP_OPENMP` | Runtime | Target dir |
|---|---|---|---|
| `off` | `off` | none (ggml's own thread pool) | `target-off/` |
| `libomp` | `libomp` | **LLVM 20.1.8 libomp, static PIC `libomp.a`**, built with GCC | `target-libomp/` |
| `gomp` | `gomp` | system `libgomp.so.1` (dynamic; the "what the ADR assumed" runtime) | `target-gomp/` |
| `gomp-static` | `gomp-static` | `libgomp.a` (Q1) | `target-gompstatic/` (CLI only) |

**Static libomp build.** `llvm-src/` is a shallow, sparse clone of `llvmorg-20.1.8` (commit `87f0227c`; dirs `openmp runtimes cmake llvm/cmake llvm/utils third-party`; 55 MB). Built out of tree from `runtimes/` with `-DLLVM_ENABLE_RUNTIMES=openmp -DLIBOMP_ENABLE_SHARED=OFF -DCMAKE_C_COMPILER=gcc ...`, libomptarget, OMPT and OMPD off. The result is `libomp.a`, 2.1 MB. Two workarounds were needed because it is not built with clang:
1. `-DCLANG_VERSION_MAJOR=20` (`GetClangResourceDir.cmake` otherwise errors on an empty regex).
2. `-I<build>/lib/clang/20/include` in the C/C++ flags: otherwise GCC's own `omp.h` shadows LLVM's generated one and `kmp.h` fails with `'omp_atk_sync_hint' conflicts with a previous declaration`.

Relocations in `libomp.a`: `R_X86_64_64/PC32/PLT32/REX_GOTPCRELX/TLSGD` only (no `R_X86_64_32`, no `TPOFF32`). `libomp.a` provides 128 `GOMP_*` entry points (`GOMP_parallel`, `GOMP_barrier`, ...); GCC-compiled ggml links against them and runs. `build.rs` adds `-ldl -latomic` for it; neither shows up as NEEDED (not tested without them, see below).

Reproducing the old result: `target-off` gives `3fbef7b5b5cc…` for `en_clean.wav` / base / 4 threads, **the same as the native-core README**, and the `off` `libwsp_native.so` is byte-for-byte the same size as the previous spike's (5 153 696 B).

## 1. libgomp static feasibility

| | Result |
|---|---|
| `gcc -shared t.o -Wl,-Bstatic -lgomp` (Ubuntu GCC 13 `libgomp.a`) | **fails**: `ld: libgomp.a(icv.o): relocation R_X86_64_TPOFF32 against hidden symbol 'gomp_tls_data' can not be used when making a shared object` |
| Same via rustc/cdylib (`WSP_OPENMP=gomp-static`, `-p wsp-ffi`) | **fails**: `R_X86_64_TPOFF32 against gomp_tls_data cannot be used with -shared`, plus `R_X86_64_PC32 cannot be used against symbol 'stderr'; recompile with -fPIC` |
| Same for the **CLI executable** (`-p wsp-cli`) | **links and works**: NEEDED = libstdc++, libm, libgcc_s, libc, ld-linux only; en_clean/base/4 threads result hash `3fbef7b5b5cc` = reference |

`readelf -r libgomp.a`: 693 `R_X86_64_TPOFF32` (648 against `gomp_tls_data`, 45 against `goacc_tls_data`): local-exec TLS, which is only valid in an executable. So the distro `libgomp.a` is non-PIC-TLS and unusable in a shared object; usable in the CLI.
**"Does GCC officially support it?"**: not verified (no GCC doc or bugzilla entry was fetched). The empirical statement above is all this spike has. Rebuilding libgomp from GCC sources with a different TLS model was not tried.

## 2. Static LLVM libomp in cdylib and CLI

| | `off` | `libomp` (static) | `gomp` (dynamic) |
|---|---|---|---|
| `libwsp_native.so` unstripped / stripped | 5 153 696 / 4 562 584 | **5 699 760 / 5 033 696** | 5 151 944 / 4 561 112 |
| `wsp` unstripped / stripped | 5 187 056 / 4 584 808 | **5 732 760 / 5 055 736** | 5 185 304 / 4 583 336 |
| Δ vs `off` (cdylib, unstripped / stripped) | | **+546 KB (+10.6 %) / +471 KB (+10.3 %)** | −2 KB |
| NEEDED (cdylib and CLI, identical) | libstdc++, libm, libgcc_s, libc, ld-linux | **same: no libomp, no libgomp** | **+ libgomp.so.1** |
| Dynamic exports (`nm -D --defined-only`) | 7 | **7** | 7 |

- **Exports of the libomp cdylib:** exactly `wsp_info wsp_model_free wsp_model_load wsp_string_free wsp_transcribe_buffer wsp_transcribe_path wsp_transcribe_samples`. Zero `omp`/`kmp`/`GOMP` symbols defined or undefined in `.dynsym` (Rust's version script hides them). `LD_DEBUG=bindings` in PHP with imagick loaded: **0** dynamic bindings from `libwsp_native.so` to any `GOMP_*`/`omp_*`/`kmp*` symbol; the internal calls are resolved at static link time (`results/5d-libomp-bindings.txt`).
- **OpenMP really runs:** `wsp info` shows `OPENMP = 1` for libomp and gomp (absent in `off`); `KMP_SETTINGS=1` prints the LLVM runtime banner from the static build (`KMP_BLOCKTIME=200` default); 4 threads exist in `/proc/<pid>/task` during a `threads:4` run.
- **GOMP compatibility:** GCC-emitted `GOMP_parallel`/`GOMP_barrier` calls link against `libomp.a` and run; results are byte-identical (Q4).
- **Init-time:** the cdylib has `_GLOBAL__sub_I_kmp_global.cpp` and `_GLOBAL__sub_I_kmp_affinity.cpp` constructors (no AVX; see Q8).

## 3. Vendored libgomp (renamed soname, `$ORIGIN`)

Done in the Ubuntu container with `patchelf`: `libgomp.so.1` copied to `libgomp-9764c1d1.so.1` (hash prefix of the file), `--set-soname` on it, `--replace-needed libgomp.so.1 libgomp-9764c1d1.so.1 --set-rpath '$ORIGIN'` on the `gomp` cdylib (`vendor/wsp-gomp/lib/`; the libgomp copy is 375 KB).
- **Loads from PHP in an image without any libgomp** (`ldconfig -p | grep -c gomp` = 0): callbacks + transcription work (hash `3fbef7b5b5cc`). Control: the unpatched `gomp` cdylib in the same image fails with `Failed loading ... libgomp.so.1: cannot open shared object file`.
- **Symbol binding with imagick** (`LD_DEBUG=bindings`): `libMagickCore` binds `GOMP_parallel` to `/lib/x86_64-linux-gnu/libgomp.so.1`; `libwsp_native.so` binds `GOMP_parallel`/`GOMP_barrier` to its own `libgomp-9764c1d1.so.1`. Two libgomp instances coexist (the renamed soname gives two distinct libraries, each with its own pool: 7 threads after both ran); Imagick signatures unchanged. Both versions the same here, so a skew between the two libgomp versions was not tested.
- Fork: still hangs (same libgomp code): see Q5c.

## 4. Output identity

Command: [matrix.sh](matrix.sh) per variant × path, then [cmp-matrix.py](cmp-matrix.py) (same raw-bytes extraction as `compare.py`). Paths: Rust library (`examples/rustlib`), CLI, FFI `path` (PHP 8.3.6 in `ubuntu:24.04`). Fixtures `en_clean.wav`, `en_clean_44k_stereo.mp3`, models base and tiny, threads 1/2/4; plus `en_long_3m.wav` (base, 4 threads). 13 groups × 9 outputs (3 variants × 3 paths) = **117 payloads; every group has exactly one distinct hash** (no empty outputs; full list in [results/identity-matrix.txt](results/identity-matrix.txt)).

| Group | Hash (sha256 prefix of the raw `result`) |
|---|---|
| base / en_clean / t1, t2, t4 | `3fbef7b5b5cc` |
| base / mp3 / t1, t2, t4 | `f962be9c82e4` |
| base / en_long_3m / t4 | `9dbb1a864f23` |
| tiny / en_clean / t1, t2, t4 | `f962be9c82e4` |
| tiny / mp3 / t1, t2, t4 | `9a06e6b6a576` |

So OMP-on (static libomp and dynamic libgomp) = OMP-off rebuilt in this session, for every thread count tried (also across thread counts: 1/2/4 give the same hash). `gomp-static` CLI: `3fbef7b5b5cc` too. Debian-11 / manylinux builds also match (Q7).
First matrix attempt had all FFI outputs empty because `models/` is a symlink outside the Docker mount (stderr was discarded); the FFI rows were rerun with the parent directory mounted and checked non-empty.

## 5. ADR 0004 checks (PHP 8.3.6 FFI, Docker `ubuntu:24.04`, `php8.3-imagick`)

Driver: [php/omp_checks.php](php/omp_checks.php). Raw output in [results/](results/).

**a. Callbacks only on the calling thread: confirmed.** base/en_clean/t4: `progress_calls=2, abort_calls=33, offthread_progress=0, offthread_abort=0` for off, libomp and gomp (PHP-side counts equal the core's). The long runs in (b) also ended `aborted` with no off-thread incident (the aborted envelope carries no `diag`, so off-thread counts were only read from the completed run).

**b. SIGALRM handler in PHP during an FFI call (en_long_3m, base, 4 threads, `pcntl_async_signals(true)`, handler sets a flag the abort callback reads): works in all variants.** The handler ran at the next abort poll (handler time = abort-callback-sees-flag time in every run) and the run returned `aborted` ~1 ms later. Latency from the alarm to the handler:

| Variant | alarm → handler (ms), alarm at 2 / 3 / 4 / 5 / 6 / 7 s |
|---|---|
| off | 4 / 1 / 209 / 5 / 1 / 150 |
| libomp | 628 / 1 / 2 / 148 / 303 / 214 |
| gomp | 586 / 3 / 126 / 460 / 2 / 176 |

One run per cell. The latency is the gap to the next abort poll, from ~0 to ~630 ms in these samples. OMP-off reached 209 ms at most, OMP-on 628 ms, but the samples are too few to say OMP changes the poll gap. A `libomp` build from manylinux on Debian 11 gave 615 ms once.

**c. Fork safety** (parent transcribes with 4 threads, `pcntl_fork`, child transcribes with 4 threads, 40 s timeout):

| Variant | Child |
|---|---|
| off (control) | completes in 1.6 s, same hash |
| **libomp (static)** | **completes in 1.56 s, same hash** (parent has 4 threads alive at fork) |
| **gomp (libgomp.so.1)** | **hangs: killed at the 40 s timeout** (also with the vendored renamed libgomp, 15 s timeout) |

The libomp result was also reproduced on Debian 11 (Q7).

**d. Coexistence with ext-imagick.**
- `ldd imagick.so`: `libgomp.so.1` (directly) via `libMagickWand/libMagickCore-6.Q16.so.7`; ImageMagick 6.9.12-98 Q16. `/proc/self/maps` of the PHP process shows `libgomp.so.1.0.0` already mapped at startup.
- **Surprise:** `imagick.set_single_thread` defaults to **1** in the Ubuntu package and the Imagick thread resource limit reads 1 (even with `-d imagick.set_single_thread=0`), so an unconfigured Imagick op doesn't use OpenMP at all (ran at 1 thread, 3.1 s). I called `Imagick::setResourceLimit(RESOURCETYPE_THREAD, 4)`; then `blurImage(0,12)` + `resizeImage` on a 3000² gradient takes ~1.0–1.2 s and 4 threads appear.
- Test: Imagick op → transcribe → Imagick op → transcribe → Imagick op, in one process. Result for off, libomp (static) and gomp: **no crash, no `OMP: Error`, no hang; transcription hash `3fbef7b5b5cc` each time; Imagick signature identical across the three Imagick runs** (deterministic gradient + swirl; first attempt with random noise made the signature check meaningless and was replaced). With libomp, 7 threads exist afterwards (4 libgomp-side + 3 libomp workers), gomp shares the one libgomp (4). `KMP_DUPLICATE_LIB_OK` was unset throughout.
- **Duplicate-runtime detection of libomp** ([results/5d-duplicate-runtime.txt](results/5d-duplicate-runtime.txt)). LLVM 20's `__kmp_register_library_startup` registers in shared memory (`/dev/shm/__KMP_REGISTERED_LIB_<pid>_<uid>`), falling back to `/tmp`, then to the env var; an existing live registration makes it print `OMP: Error #15` and abort unless `KMP_DUPLICATE_LIB_OK` is set. (The `__KMP_REGISTERED_LIB_<pid>` env var is only the last fallback in 20.x.) Observed:
  - static-libomp cdylib + a library linked to **libgomp.so.1**: fine, both orders.
  - static-libomp cdylib + a library linked to Ubuntu **libomp.so.5 (LLVM 18)**: fine, both orders. No error was printed (no explanation attempted).
  - static-libomp cdylib + a shared LLVM **20.1.8** `libomp.so`: fine, both orders (not explained: I expected a collision).
  - **Two copies of the libomp-static cdylib** (renamed copy) in one process: first transcribes; the second prints **`OMP: Error #15: Initializing libomp.a, but found libomp.a already initialized.`** and the process dies (exit 139). With `KMP_DUPLICATE_LIB_OK=TRUE` both run and give identical output (7 threads).
  - A static libomp in the cdylib therefore breaks only if two statically-embedded libomp copies meet (e.g. two packages shipping the same trick), not against imagick's libgomp.

## 6. Oversubscription with OpenMP on

Base model, `en_clean.wav`, CLI `infer_ms` in Docker on this host (22 logical CPUs, hybrid P/E; CPUs 0,1,3,6 are four distinct P cores). One run per cell unless said; raw in [results/q6.jsonl](results/q6.jsonl), [results/q6b.jsonl](results/q6b.jsonl).

**Single process, `--cpuset-cpus=0,1` (2 pinned CPUs):**

| threads | off | libomp | gomp |
|---|---|---|---|
| 1 | 4.9 s | 4.9 s | 4.6 s |
| 2 | 3.5 s | 2.8 s | 3.1 s |
| 4 | **32.0 s** | 2.9 s | 2.8 s |
| 8 | **89.3 s** | 2.8 s | 2.8 s |

**Single process, `--cpus=2` (CFS quota, all 22 CPUs visible):** threads 2/4/8: off 2.5/3.3/3.7 s, libomp 2.5/3.0/3.8 s, gomp 2.6/3.0/3.6 s. **No collapse even with OMP off**: the cliff reproduces with CPU pinning (cpuset/affinity, `taskset`-like) but not with a bandwidth quota on this host.

**4 concurrent processes × 4 threads on 4 pinned cores** (4 containers sharing `--cpuset-cpus=0,1,3,6`); one process alone on the same 4 cores: off 1.7–2.3 s, libomp 1.5–1.6 s, gomp 1.6–1.7 s.

| Variant | per-process infer time, 4×4 | n |
|---|---|---|
| off | **56.1–57.8 s** (wall 58.3 s) | 4 |
| libomp (static), default | mean **7.8 s** (6.2–8.5 s) | 12 |
| gomp, default | mean **5.7 s** (5.2–6.0 s) | 12 |
| libomp, `KMP_BLOCKTIME=0` | mean 5.8 s (5.4–6.0 s) | 12 |
| gomp, `OMP_WAIT_POLICY=passive` | mean 5.7 s (5.3–6.0 s) | 12 |

ADR 0004's 66 s → 4.4 s (a different machine) is the same shape: off collapses ~35× relative to its solo time; with OMP on, 4×4 costs ~3.6–5× the solo time (≈ the 4× expected from sharing cores). **libomp with default settings is ~37 % slower than libgomp in this contended case**, and `KMP_BLOCKTIME=0` (libomp's default is 200 ms of spinning after a parallel region) brings it to libgomp's time. Alone, libomp is not slower than gomp (1.55 vs 1.63 s).

## 7. glibc floor

`objdump -T`, max versions required:

| Build | NEEDED | GLIBC | GLIBCXX | CXXABI |
|---|---|---|---|---|
| Ubuntu GCC 13, `off`, cdylib and CLI | libstdc++, libm, libgcc_s, libc, ld-linux | 2.38 | 3.4.29 | 1.3.9 |
| Ubuntu GCC 13, `libomp`, cdylib and CLI | same | **2.38** | 3.4.29 | 1.3.9 |
| Ubuntu GCC 13, `gomp` | + libgomp.so.1 | 2.38 | 3.4.29 | 1.3.9 |

OMP-on does not raise the floor over OMP-off. The 2.38 comes from `__isoc23_strtol/sscanf` (GLIBC_2.38, GCC 13 + glibc 2.38 headers redirecting C23 `strtol`) in both; libomp adds `__isoc23_fscanf` (also 2.38), `pthread_*`/`dlsym` at 2.34, `pthread_getaffinity_np` 2.32, `gettid` 2.30.

**manylinux_2_28 rebuild** (`quay.io/pypa/manylinux_2_28_x86_64`, GCC 14.2.1 gcc-toolset, glibc 2.28, rustup rustc 1.100.1, cmake 4.5.1; libomp rebuilt inside with that GCC; [build-manylinux.sh](build-manylinux.sh)):

| Build | NEEDED | GLIBC | GLIBCXX | size (cdylib / CLI) |
|---|---|---|---|---|
| default (dynamic libstdc++) | libdl, libstdc++, libm, libpthread, libgcc_s, libc, ld-linux | **2.28** | **3.4.22** | 5 698 592 / 5 732 888 |
| `WSP_STATIC_CXX=1` (libstdc++.a) + `-static-libgcc` | libdl, libm, libpthread, libgcc_s, libc, ld-linux (**no libstdc++**) | 2.28 | none | 6 459 120 / 6 492 424 (+760 KB) |

- **`-static-libstdc++ -static-libgcc` via `RUSTFLAGS` link-args alone had no effect** (first attempt produced byte-identical files to the default); static libstdc++ needed the `build.rs` change (`static=stdc++` + search path from `g++ -print-file-name=libstdc++.a`). `-static-libgcc` didn't remove `libgcc_s.so.1` from NEEDED (Rust std links it itself; versions needed: `GCC_4.2.0`).
- The default manylinux build is already at GLIBCXX 3.4.22 (the gcc-toolset links `libstdc++_nonshared.a` for newer symbols).
- **Loads in Debian 11** (`php:8.3-cli-bullseye` + `docker-php-ext-install ffi pcntl`, glibc 2.31, libstdc++6 10.2.1, PHP 8.3.24; bullseye apt had to be repointed to `archive.debian.org`): both manylinux builds load via FFI and run the CLI; the **Ubuntu-GCC13 cdylib fails to load there** (control; `Failed loading` — GLIBC_2.38).
- **Output vs Ubuntu GCC 13:** 17 payloads (base+tiny × wav+mp3 × threads 1/4, plus base/en_long_3m/t4 on the CLI) from the dynamic manylinux build on Debian 11, FFI and CLI, compared with the Ubuntu OMP-off payloads: **all 17 byte-identical** (toolchain GCC 14 vs 13 did not change output here). The static-libstdc++ build: en_clean/base/t4 FFI and CLI identical.
- libomp fork-safety also held on Debian 11 (child completed, same hash) for both builds.

## 8. Below-baseline CPU

- **Static:** AVX/BMI/FMA code lives only in `libggml-cpu.a` objects (258–2366 VEX-ish instructions per object); `whisper.cpp.o`, `ggml*.o` in `libggml-base.a` have **0** and `libggml-cpu.a` objects have **no `.init_array`/ctor sections**. The final cdylib's `.init_array` (resolved through `R_X86_64_RELATIVE`) has 3 entries OMP-off (`ARGV_INIT_ARRAY`, `frame_dummy`, `_GLOBAL__sub_I_whisper.cpp`) and 5 OMP-on (+ `_GLOBAL__sub_I_kmp_global.cpp`, `_GLOBAL__sub_I_kmp_affinity.cpp` from libomp); disassembly of each: 0 VEX/BMI instructions ([q8_init.py](q8_init.py)). The CLI is the same. Only first-level constructor bodies were checked, not everything they call.
- **Dynamic, qemu-user 8.2.2** (Ubuntu `qemu-user`), `-cpu Nehalem` (no AVX). **Positive control first:** a 1-instruction `vpaddd ymm` binary exits 132 (SIGILL) under Nehalem and SandyBridge and runs under Haswell (an earlier control using AVX2 intrinsics was constant-folded and proved nothing; replaced).
  - `dlopen(libwsp_native.so)` via a small C program: **loads OK** under Nehalem (off and libomp). No SIGILL at load.
  - Then `wsp_info()` (first call into ggml-cpu code): **SIGILL (rc 132)**, same for the CLI `wsp info`, both off and libomp. Under `-cpu Haswell` `wsp info` works (reports `AVX2 = 1 ... OPENMP = 1`).
  - So the failure is at the first call into ggml-cpu, including the "harmless" feature report; **a Rust-side CPU check would have to run before any ggml call** and cannot use `wsp_info()`. No inference was run under qemu (the model path in my first qemu script was wrong; not repeated).

## Not tested

- GCC's official stance on static libgomp in shared objects (no doc or bugzilla fetched); a libgomp rebuilt from GCC source with PIC TLS.
- Whether `-ldl`/`-latomic` are needed for `libomp.a` (also on manylinux); they were passed and dropped by `--as-needed`.
- libomp-related Rust crate story beyond: a source build against a prebuilt static whisper.cpp needs `libomp.a` plus `-ldl -latomic` (and a libomp built non-clang with the two workarounds above) on the link line; a static archive means no extra `.so` for Rust app authors, a vendored `libgomp` does.
- A second libgomp *version* alongside the vendored one; Herd/FrankenPHP/Swoole SAPIs; ZTS PHP; musl/Alpine (libomp or libgomp); arm64 and macOS (libomp on macOS, any clang-built runtime); `large-v3-turbo` and quantised models under OMP-on; more than one run for most timings; hybrid-core scheduling effects (this laptop has P and E cores); cgroup quota with fewer visible CPUs (e.g. a CI runner).
- Why static libomp 20 does not collide with a shared libomp 20 / LLVM 18 `libomp.so` in the same process but does collide with a second static copy.
- Inference under a below-baseline CPU model; Intel SDE.
- `KMP_DUPLICATE_LIB_OK` behaviour beyond the two-copy test (crashes/incorrect results the message warns about were not provoked: identical output in the one run).
- Fork when the parent's libomp pool has been idle for longer than `KMP_BLOCKTIME` (parent forked immediately after transcribing).
- Rebuilding `libomp.a` with clang (the intended toolchain); linking libomp built by one GCC into the manylinux GCC (not done: it was rebuilt in-container).

## Reproduce

```
# static libomp
cmake -S llvm-src/runtimes -B build-libomp -DLLVM_ENABLE_RUNTIMES=openmp -DLIBOMP_ENABLE_SHARED=OFF -DCLANG_VERSION_MAJOR=20 \
  -DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++ -DCMAKE_C_FLAGS="-fPIC -I$PWD/build-libomp/lib/clang/20/include" \
  -DCMAKE_CXX_FLAGS="-fPIC -I$PWD/build-libomp/lib/clang/20/include" -DOPENMP_ENABLE_LIBOMPTARGET=OFF \
  -DLIBOMP_OMPT_SUPPORT=OFF -DLIBOMP_OMPD_SUPPORT=OFF -DCMAKE_INSTALL_PREFIX=$PWD/libomp-install   # then make install (needs one cmake re-run: omp.h is generated first)
WSP_OPENMP=libomp WSP_LIBOMP_DIR=$PWD/libomp-install/lib CARGO_TARGET_DIR=$PWD/target-libomp cargo build --release --examples
./run-matrix.sh; ./run-matrix-ffi.sh; python3 cmp-matrix.py      # Q4
./dk.sh wsp-omp-php php php/omp_checks.php target-libomp/release/libwsp_native.so {cb|alarm N|fork T|imagick} models/ggml-base.bin fixtures/en_clean.wav
./q6.sh; ./q6b.sh                                                # Q6
docker run --rm -v $PWD/..:/p quay.io/pypa/manylinux_2_28_x86_64 bash /p/openmp/build-manylinux.sh   # Q7
```
Docker images used (Dockerfiles in [php/](php/)): `wsp-omp-php` (ubuntu:24.04 + php8.3-cli, php8.3-imagick, libgomp1, patchelf), `wsp-omp-dev` (+ gcc, libomp5-18), `wsp-php-nogomp`, `wsp-bullseye`.
