---
status: accepted (2026-12-19, after the spike in ticket 13)
---

# A Rust Native core behind a JSON C ABI; PHP uses FFI and falls back to a per-job process

whisper.cpp's C ABI is unstable: by-value structs grow without a SOVERSION bump. PHP can load native code with no setup only through FFI under CLI SAPIs, and only when ext-ffi is installed, or through a subprocess. So every language package goes through one project-owned **Native core**, pinned to an exact whisper.cpp **source commit** (asserted at build time). It is written in Rust (its own sys crate with a small C shim that alone touches upstream's by-value structs, Symphonia to decode, rubato to resample) and exposes a deliberately small C ABI:
- opaque model handles;
- three audio inputs: a file path, an in-memory buffer (both sniffed by content), and samples (16 kHz mono f32, no decoding);
- options in and an envelope out as JSON strings (`{ok, result, diag}` or `{ok:false, error:{code,message}}`), with an explicit function that frees returned strings;
- typed callbacks for progress and abort only, plus `user_data`. They fire only on the calling thread;
- an info call reporting the Native core version, the engine commit, the target and the loaded kernel path.

PHP uses the **FFI adapter** where the runtime allows it, and otherwise the **process adapter**, which runs the core's CLI executable once per transcription. Rust depends on the core's library crate from source, with only whisper.cpp prebuilt and hash-pinned. Go (deferred) will use purego over the same prebuilt library.

## Why it's surprising

- **Rust for a PHP-first project.** The Native core decodes untrusted uploads inside long-running workers, so memory safety matters there. The Rust crate is the committed second language and needs its own sys layer anyway. A C/C++ core (dr_libs or miniaudio plus libsamplerate) would have meant a simpler single-toolchain build.
- **JSON across a C ABI.** A typed options struct would bring back the very ABI drift we're escaping, and every option change would touch cbindgen, `FFI::cdef` and the purego definitions. JSON makes adding an option non-breaking, and the result JSON is also the specification's serialisation and the conformance suite's output. Parsing it costs nothing next to inference.
- **Two PHP adapters.** The FFI adapter keeps a model loaded across jobs in queue workers and Octane (Swoole and RoadRunner workers report `PHP_SAPI = cli`). The process adapter is the only path that works unchanged on FPM, FrankenPHP and the official Docker images without ext-ffi. Its kill-based timeout also makes up for whisper.cpp only checking abort between encode/decode steps. Config: `adapter: auto | ffi | process`. `auto` picks FFI only if (the SAPI is CLI or `ffi.enable` is true), ext-ffi is loaded and the Native core loads; an explicit `ffi` fails loudly.

## Considered options

- **Independent implementations per language** (whisper-rs, cgo or purego, PHP FFI), with parity held by the spec. Rejected: three decode stacks rule out byte-exact conformance, and whisper-rs isn't an upstream for us.
- **Subprocess only for PHP.** Simpler and crash-isolated, but every job reloads the model (58–126 ms for `base`, 0.5–0.9 s for `large-v3-turbo` in the spike), and charting ruled out making the subprocess the default.
- **Restating the v1 bar as "ext-ffi present".** Rejected: it breaks on the official `php` images.

## Consequences

- The conformance suite checks what sits above the Native core (option marshalling, audio feeding, result mapping, model management), not independent reimplementations. Within one target, results are byte-exact across languages and adapters (the spike showed this on all 3 v1 targets). Across targets they aren't, and the tolerance classes apply.
- Goldens are keyed by **target** (OS + architecture + ISA baseline, which fixes the toolchain) and Native core version. macOS arm64 and Linux arm64 differ at the same baseline.
- Model registry and cache stay per language: a shared registry data file plus a cache layout defined in the spec. The Native core does no networking. It does spawn the external decoder (ffmpeg, invoked and never linked) when content sniffing fails.
- The process adapter's timeout kills the CLI **and every process it started**, so a spawned ffmpeg isn't orphaned. *Amended (#44):* not by process group. PHP's `proc_open` cannot start a child in a group of its own (no `setsid`, `setpgid`, or option for it), and the core starts ffmpeg in its own group, so a group kill would miss it anyway. The adapter walks the parent pids (`/proc`, or `ps`), freezes the tree with SIGSTOP until no new member appears, and SIGKILLs it (`ProcessTree`). A process whose parent already died is out of reach; ffmpeg reads a pipe the CLI owned and ends on EPIPE. Row in the upstream gap register.
- The engine pin is checked at build time. At load, each language package checks the Native core version it pins against the info call and fails with `version_mismatch` (renamed `core_version_mismatch` by ticket 19's error categories).
- An engine upgrade means: bump the pinned commit, rebuild for each target, regenerate the goldens, and release. Packages pin a Native core version plus a SHA-256 for each target, and never float.
- The engine is built with OpenMP on, with a static LLVM libomp linked into the Native core on every target ([ADR 0004](0004-openmp-on-in-native-core.md), amending the spike's OpenMP-off build).
- The cdylib, the CLI and the Rust crate share **one static whisper.cpp build per target, with one ISA baseline** (no runtime-loaded CPU variants). Otherwise the byte-exact claim fails, because the kernel path changes output (see ticket 08).
- FFI hosts register the progress and abort callbacks **once per process** as C function pointers and pass per-job state through `user_data`. PHP FFI allocates a trampoline each time a closure is passed, freed only at request end, so per-job closures grow a worker's memory without bound.
- If the FFI adapter fails on a target, that target ships process-only. If the process adapter fails, or the Native core can't be built for a target, that triggers a reshape under ADR 0001. The spike hit neither case.
- How each package receives the Native core per target (an explicit verified install step for PHP, a partially linked static object for Rust) is recorded in [ADR 0006](0006-native-core-delivery.md).
