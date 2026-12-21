---
status: accepted (2026-12-19, ticket 18); amended for Go (2026-12-19, ticket 26); partial link verified and amended (2026-12-21, ticket 39)
---

# PHP fetches the Native core with an explicit verified install step; Rust links a partially linked static object

Neither Composer nor Cargo can deliver a per-target native binary the way we need. So the Native core is not shipped inside any package. Each core release publishes two archives per target to GitHub Releases, each with a SHA-256 and a provenance attestation:
- the **shared archive**: the cdylib, the CLI, licences and notices, used by PHP and later Go;
- the **static archive**: one partially linked object, used by Rust.

Every package pins an exact core version plus the SHA-256 for each target, and refuses anything that doesn't match, **at install and again before every load or exec**. In Laravel the core sits in a writable directory (`storage/`), and a replaced library can report any version, so the presence-means-verified rule that ADR 0003 applies to model data isn't enough for executable code:
- **FFI:** hash once per process before `dlopen`.
- **Process adapter:** hash once per worker, then on each job compare the file's inode, size and mtime, and re-hash if they changed.
- **Plain PHP without a worker:** hash on every call.
- **Overrides:** the check applies under `SUSSURRANTE_WHISPER_CORE_DIR` too.
- **Errors:** a mismatch is a typed error distinct from "not installed".

Hashing ~5 MB costs milliseconds, next to 58 ms or more to load even `base`. The window between the check and the load stays open and is documented.

- **PHP:** `composer require` installs only PHP code. `php artisan whisper:install`, or `vendor/bin/sussurrante-whisper install` without Laravel, downloads the shared archive for the host's target and verifies it. It then unpacks it to `<cache>/core/<version>/<target>/` and sets the CLI's exec bit itself. The same command fetches the default model. A directory gets its final name only once verified, the same rule as the model cache (ADR 0003). A missing core fails at load with a typed error naming the command. Overrides: a core-directory env/config for read-only or pre-built images, and a mirror for air-gapped installs.
- **Rust:** the sys crate's `build.rs` downloads the static archive and checks its pinned hash, following the `ort-sys` pattern. It skips the download on docs.rs and offline, and honours `SUSSURRANTE_WHISPER_LIB_PATH` and `SUSSURRANTE_WHISPER_MIRROR`. The archive is one `ld -r` object holding whisper.cpp, ggml, the static LLVM libomp and, on Linux, the static libstdc++. Only the shim's C symbols stay global; macOS uses the system libc++. That keeps one object free of the GCC 14 toolchain's `GLIBCXX` requirements on older distributions, and stops libomp from capturing another library's `GOMP_*` calls. Both problems were reproduced in `research/rust-static-link.md`.

  **This linkage is conditional on verification in the build effort.** The research localized symbols only for libomp, in a small case. It linked static libstdc++ only with its symbols exported, and never ran the partial link on the full archive or on macOS. Fallbacks:
  - **Linux:** static libstdc++ with its symbols left global. That was tested and works, but exports about 1,900 symbols.
  - **macOS:** an exported-symbols list (`ld -r -exported_symbols_list`) or `nmedit`.

- **Go** (amendment, ticket 26): the same explicit, verified install step as PHP. `w.Core().Install(ctx, progress)`, or the CLI (`go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper@vX install`), downloads the shared archive for the host's target into the same `<cache>/core/<version>/<target>/`, so PHP and Go on one host share it. The module pins the core version and the SHA-256 for each target, checks the hash before every `dlopen`, and loads the cdylib through purego (the FFI adapter, no cgo). A missing core fails at load with `core_not_installed`, naming the command. No env var is needed. `SUSSURRANTE_WHISPER_CORE_DIR` and `SUSSURRANTE_WHISPER_MIRROR` work as in PHP. Because `dlopen` happens after the Go-side CPU check, Go can guarantee `cpu_unsupported` before any SIGILL, which Rust can't (see the Rust crate's API ticket). Go declares the core install optional surface.

## Considered options

- **A Composer plugin that downloads the target's archive:** every project needs an `allow-plugins` entry, non-interactive installs fail without one, and `--no-plugins` leaves no binary. So it would need a second mechanism behind it anyway.
- **A fat Composer package with all three targets:** public Packagist serves the tag zipball, so about 30 MB of binaries would land in the split repo's git history on every core release, and every install would carry all targets.
- **The Rust crate linking the prebuilt cdylib dynamically:** cargo has no way to make `cargo run`/`cargo test` or the user's binary find the `.so`, and a dependency can't set the binary's rpath. `ort` needs copy and dlopen workarounds for this.
- **Linking `libstdc++_nonshared.a` from the toolset:** this works only through the toolset's linker script, which a user's toolchain never reads. Its redistribution terms are also unclear.
- **A `build-from-source` cargo feature:** it brings back the C++ toolchain requirement, and its output wouldn't match the goldens. The escape hatch is `LIB_PATH` pointing at an archive built with the published build script, which gets the unverified support tier.
- **Go: one module per target that `//go:embed`s the cdylib, extracts it to the cache, checks its hash and `dlopen`s it** (the DuckDB per-platform-module pattern, combined with purego). This gives true "`go get` and go" with sumdb integrity. It was deferred, not rejected. It needs three extra modules per core release, whose binaries land either in git history (the objection to the fat Composer package) or behind a vanity domain with self-hosted module serving. It adds about 5 MB to every consumer binary, and no project was found using the embed-extract-`dlopen` pattern. It can be added later without breaking anything, as an optional module that pre-populates the same core directory.

## Consequences

- `composer install` alone doesn't give a working install. Deploys must provision the cache root, which they already do for models.
- Two copies of libomp in one process still abort with `OMP: Error #15`, so the Rust docs must say so.
- The partial link was verified in the build effort (#39, amendment below). Neither fallback was needed in its named form; the links needed four additions the research did not foresee.
- A core is released only when its bytes change, and conformance runs on the exact release artefacts before anything is published.

## Amendment (2026-12-21, ticket 39): the partial link, verified

The object is made by `core/whisper-sys/partial_link.rs`, which `whisper-sys/build.rs` runs on every build, so the reference driver, the CLI and the cdylib all link the same `libwsp_engine.a` (one `ld -r` object) and the existing per-target checks cover it. The build fails if the symbol check finds anything wrong. `cargo xtask core check-static-object` re-runs the check, and `relink-static-object` links the same inputs the wrong way to show the check go red.

**What it verifies, and how.**
- *Linux, no `GLIBCXX`.* The object embeds the compiler's `libstdc++.a`, and the check fails on any C++ runtime symbol left undefined, so the final link cannot bring a `GLIBCXX` or `CXXABI` requirement. This is stricter than "nothing above the floor": a linked binary may need none (`cargo xtask core check-linux-binary`, which now also fails on an exported `GOMP_*`, `omp_*` or `kmp*` symbol).
- *No captured `GOMP_*`.* Only the shim's `wsp_shim_*` symbols are global, and no OpenMP or engine symbol stays undefined. A behavioural test links the object next to a library built with `-fopenmp`: that library's `GOMP_parallel` binds to `libgomp.so.1`, and with the object linked without localization it binds to the executable's libomp (the research's measurement, repeated on the full object).
- *The checker can go red.* The same inputs linked three wrong ways (no localization, no libomp, no libstdc++) are each rejected. Unit tests cover the same on canned `nm` output and on small real objects.
- *Linked by a user's toolchain.* In `almalinux:8` with GCC 8.5, with no C++ compiler installed, the reference driver is built against the object that the GCC 14 `manylinux_2_28` build produced (`SUSSURRANTE_WHISPER_LIB_PATH`, the consumer's route). It runs next to the manylinux-built driver on the same glibc 2.28, with identical Transcripts, and it passes the goldens on the host.
- *macOS* (system libc++, only libomp embedded). `ld -r -exported_symbols_list` is the route that shipped: the check finds exactly the 19 `wsp_shim_*` symbols global, `nmedit -s`, the build's automatic fallback when the first route leaves a global, never ran on the shipped object; it ran only on the deliberately wrong `no-libomp` object in the red case, where the check still went red. The check goes red for the object linked without localization and without libomp. The reference driver that links it loads only `/usr/lib/libc++` and `libiconv`, exports no OpenMP symbol, and passes the goldens after being stripped and re-signed.

**What changed from the research.**
1. *Only the shim's symbols global* meant the shim must also forward the ten `whisper_*` calls Rust made directly (`wsp_shim_free`, `wsp_shim_lang_str` and the rest). Keeping `whisper_*` global would collide with a second whisper.cpp or `whisper-rs` in the same link.
2. `objcopy --keep-global-symbols` leaves two kinds of symbol global: GNU unique symbols (libstdc++'s inline statics), which `--weaken-symbols` turns into weak ones first, and common symbols (GCC's `.gomp_critical_user_*` locks), which `ld -r -d` defines first. On macOS neither `-exported_symbols_list` nor `nmedit` localizes a common symbol (and `ld -r` rejects `-d`), so ggml is built with `-fno-common` and a generated assembler object defines libomp's two lock symbols (`.gomp_critical_user_`, `.gomp_critical_user_.reduction.var`) for real first.
3. libstdc++ refers to `__cxa_pure_virtual` only weakly, which pulls nothing from an archive: `-u __cxa_pure_virtual`.
4. The Linux object also embeds the compiler's `libgcc.a`. GCC 10 and later emit arm64 outline atomics that GCC 8's `libgcc.a` lacks (the object is the one place the compiler version is known).

Every workaround is a row in `docs/upstream.md`. Not covered: a user's executable that embeds a second libomp (still `OMP: Error #15`, above); the glibc-dependent Transcripts of ADR 0005, which this link neither causes nor fixes.
- **A private libstdc++ in the object (untested).** The reverse of the dynamic option's drawback in ADR 0005: our copy of libstdc++ is local to the object, so a host process with its own libstdc++ runs two runtimes (the research, `rust-static-link.md`, lists the pitfalls: `ios_base::Init` in each copy, `std::locale` state, two `operator new`s). The risk is probably low: the boundary is a plain C ABI that exchanges no C++ object, every libstdc++ symbol is local (the check enforces it), and conformance passes. No test puts a second libstdc++ in the same process, so it stays unverified.
