## whisper.cpp and ggml (MIT)

The speech-recognition engine: [whisper.cpp](https://github.com/ggml-org/whisper.cpp) with
its tensor library ggml, built from the source commit pinned in `core/whisper-sys/engine.pin`
and linked statically. Copyright (c) 2023-2026 The ggml authors. MIT licence; the full text
follows below.

## LLVM OpenMP (Apache-2.0 WITH LLVM-exception)

LLVM's OpenMP runtime (libomp, release 20.1.8, built from the source tarball pinned in
`core/whisper-sys/libomp.pin`) is linked statically into the Native core. Its licence is the
Apache License v2.0 with LLVM Exceptions; the full text follows below. The runtime is
embedded in object form, which the LLVM exception to sections 4(a), 4(b) and 4(d) of the
licence covers. The runtime's legacy Intel licence (University of Illinois/NCSA and MIT) is
part of the same LICENSE.TXT.

<!-- linux-only:start -->
## libstdc++ and libgcc (GCC Runtime Library Exception 3.1)

The Linux targets link the C++ standard library (libstdc++) and the compiler support library
(libgcc) of the GCC 14 toolset they are built with statically, so that the binaries need no
particular libstdc++ on the host. Both are licensed under GPL-3.0-or-later with the
[GCC Runtime Library Exception, version 3.1](https://www.gnu.org/licenses/gcc-exception-3.1.html),
which allows combining them with software under other licences when the combination is
produced by an eligible compilation process, as it is here. Their source is part of the GCC
release of the toolset: <https://gcc.gnu.org/releases.html>. The GPL-3.0 text is at
<https://www.gnu.org/licenses/gpl-3.0.html>.
<!-- linux-only:end -->

## Our own code (MIT)

The Native core itself (the `sussurrante-whisper-*` crates, the C++ shim) is MIT; see `LICENSE`.
