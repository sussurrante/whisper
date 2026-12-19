---
status: accepted (2026-12-19, ticket 16). The runtime linkage was settled in ticket 17: static LLVM libomp on every target.
---

# The Native core is built with OpenMP on, with a static LLVM libomp inside it

The spike built whisper.cpp with OpenMP off, so it wouldn't have to ship libgomp. Measured afterwards, ggml's own thread pool collapses when threads exceed available cores. On 2 cores, `base` went from 2.1 s at 2 threads to 27 s at 4 and 174 s at 16. Four workers × 4 threads on 4 cores took 66 s, against 4.4 s with OpenMP on. That's the most common Laravel misconfiguration (default threads times several queue workers), and no single process can detect it, because it can't see its sibling workers. With OpenMP on the penalty is at most 8%, and output is byte-identical to OpenMP off (ticket 08).

So the Native core enables OpenMP and ships its runtime inside the package, never relying on a system copy. The runtime is **LLVM's libomp, built from a pinned LLVM release and linked statically** into the cdylib and the CLI. Its objects are merged into the prebuilt static whisper.cpp archive, so the Rust crate gets it with no extra `.so`. The cdylib exports no omp, kmp or GOMP symbols, because the version script Rust applies to cdylibs hides them. The Native core sets `KMP_BLOCKTIME=0` on its own runtime before the first parallel region. Licence: Apache-2.0 with LLVM exception, with the notice in every package.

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
- Also a release requirement: blocktime 0 must not slow single-process inference by more than 5%. Otherwise the default comes back, and the trade-off is documented.
- **Known risk:** two *static* copies of libomp in one process (ours plus another library that embeds its own) crash with `OMP: Error #15`. The documented workaround is `KMP_DUPLICATE_LIB_OK=TRUE`, which produced identical output in the spike. The SDK never sets it on its own. Two versions of our package can't meet in one process under Composer. libgomp (imagick) and shared `libomp.so` coexist with no error.
- The default thread count stays `min(4, available cores)`. `threads × workers ≤ available cores` is still documented and checked by `whisper:doctor`, now as a throughput rule rather than a cliff.
