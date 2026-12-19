# Linking the prebuilt whisper.cpp static archive into a user's Rust executable

Fact-finding only; no design decisions. Run 2026-12-19. Spike root: `.scratch/polyglot-whisper/prototypes/openmp/` (called `$OMP` below). "Measured" = I ran it; "inference" = not run. Scratch files live in the session scratchpad, nothing in the spike was edited.

## Bottom line

- **GLIBCXX drift is real but small, and the toolset already closes it for the dynamic case.** On the manylinux_2_28 image the *system* `libstdc++.so.6` is GCC 8.5 (max `GLIBCXX_3.4.25`, `CXXABI_1.3.11`). The GCC 14 toolset build of the same code needs max `GLIBCXX_3.4.22` / `CXXABI_1.3.9` (measured on `manylinux-out/dyn/*`), because `libstdc++_nonshared.a` supplies the newer symbols (std::filesystem, floating `from_chars`, etc.) statically. Without it the same objects would need `GLIBCXX_3.4.26`+ (filesystem) and more.
- **The nonshared pattern only works if the *linker* sees the toolset's `libstdc++.so` script.** That script is a toolset-internal file (`INPUT ( /usr/lib64/libstdc++.so.6 -lstdc++_nonshared AS_NEEDED (...) )`). A user's `cargo build` with plain GCC 8 never reads it, so the archive's references to the newer symbols stay unresolved (measured: undefined `std::filesystem::*`, `std::from_chars(double)`, `std::to_chars`, `_M_replace_cold`, `__throw_bad_array_new_length` when linking a GCC 14 object against only the GCC 8.5 `.so`). Shipping `libstdc++_nonshared.a` (2.0 MB, 43 members) next to the archive and emitting `static=stdc++_nonshared` from build.rs is mechanically possible; I found no primary doc describing it as a supported pattern for third parties (inference: it is a Red Hat/toolset-internal mechanism). Licence: GCC Runtime Library Exception 3.1 covers combining it into Target Code; its text does not address standalone redistribution (see Q1).
- **Static `libstdc++.a` in the user's executable works** (measured: `-static-libstdc++` binary ran against system 3.4.25 with no NEEDED libstdc++, and `WSP_STATIC_CXX=1` cdylib/CLI have zero `GLIBCXX`/`CXXABI` version needs). Cost: +760 KB, a shipped PIC `libstdc++.a`, and, if another dynamic libstdc++ is in the process, the exe exports its copy and the DSO binds to it (measured, Q1).
- **libomp clash is real in an executable, measured.** Static `libomp.a` linked into an exe exports 134 `GOMP_*`/`omp_*`/`kmp*` symbols in `.dynsym` once any shared lib on the link line references them; a libgomp-linked `libfoo.so`'s `GOMP_parallel` then binds to the exe's libomp copy. `ld -r` + `objcopy --keep-global-symbols=<list>` removed all of them (0 exported; `libfoo.so` back on libgomp) and the program worked (measured on x86-64 Linux, Ubuntu GCC 13; not re-run in manylinux).
- **macOS equivalent is documented but untested here:** `ld -r -exported_symbols_list` (man page says unlisted globals become private extern; it does not mention `-r` explicitly) or `nmedit -s list` (man page example runs it on an `ld -r` object). Not run (no macOS).
- **Dynamic-cdylib alternative has no cargo-native way to find the `.so`.** Measured with cargo 1.100.1: a `-sys` crate's `rustc-link-search=native` does not make `cargo run`/`cargo test` find a `NEEDED` `.so`, and a dependency's `cargo:rustc-link-arg=-Wl,-rpath,...` is not applied to the dependent binary (no RUNPATH). `ort` works around this with `copy-dylibs` (symlinks into `target/{,examples,deps}`) plus a documented `$ORIGIN` rustflag, and recommends `load-dynamic` (dlopen via `ORT_DYLIB_PATH`).
- **Download in build.rs vs docs.rs/offline:** docs.rs has no network; the documented hook is the `DOCS_RS` env var. ort-sys returns early on `DOCS_RS` or the `disable-linking` feature, treats `CARGO_NET_OFFLINE`/`ORT_SKIP_DOWNLOAD`/`ORT_OFFLINE` as "skip download", offers `ORT_LIB_PATH`/`ORT_LIB_LOCATION` override and `ORT_MIRROR`, verifies a hash, and caches in a user cache dir. Vendoring cannot include a build-time download (inference from cargo's model; `cargo vendor` only vendors crates).
- **Not measured:** a GCC 14 static whisper archive linked on a real RHEL 8 + GCC 8 toolchain (the spike keeps no manylinux `.a`, only the Ubuntu GCC 13 archives and manylinux cdylib/CLI); arm64 and macOS anything.

## 1. GLIBCXX drift

### What the spike has
- No manylinux static archive survives: `build-manylinux.sh` builds in `/tmp/w` inside the container and copies out only `libwsp_native.so` and `wsp` into `$OMP/manylinux-out/{dyn,static}/`. The Ubuntu GCC 13 archives are in `$OMP/target-libomp/release/build/wsp-whisper-sys/dfece175599f90db/out/lib/` (`libwhisper.a libggml.a libggml-base.a libggml-cpu.a`), `.../out/libwsp_shim.a`, plus `$OMP/libomp-install/lib/libomp.a`.
- `results/q7-manylinux-symbols.txt` (existing): dynamic manylinux build `GLIBC 2.28, GLIBCXX_3.4.22, CXXABI_1.3.9`; static-libstdc++ build has no GLIBCXX/CXXABI.

### Measured environment (the "RHEL 8 / GCC 8" case is the image itself)
`docker run quay.io/pypa/manylinux_2_28_x86_64` (already pulled): AlmaLinux 8.10, `gcc` = `gcc-toolset-14` 14.2.1, but the system lib is old:
```
/usr/lib64/libstdc++.so.6 -> libstdc++.so.6.0.25      # GCC 8.5
readelf -V ... | sort -V | tail -3   -> GLIBCXX_3.4.23 / 3.4.24 / 3.4.25
```
So "system libstdc++ of RHEL 8" = max `GLIBCXX_3.4.25`.

### Toolset linker script (measured)
```
$ cat /opt/rh/gcc-toolset-14/root/usr/lib/gcc/x86_64-redhat-linux/14/libstdc++.so
/* GNU ld script
   Use the shared library, but some functions are only in
   the static library, so try that secondarily.  */
OUTPUT_FORMAT(elf64-x86-64)
INPUT ( /usr/lib64/libstdc++.so.6 -lstdc++_nonshared AS_NEEDED (/usr/lib64/libstdc++.so.6) )
```
It points at the *system* `libstdc++.so.6` (GCC 8.5) and appends `libstdc++_nonshared.a` (`.../14/libstdc++_nonshared.a`, 2 023 838 B, 43 members: `string-inst80.o`, `istream-inst80.o`, `functexcept80.o`, `cow-*80.o`, `eh_ptr80.o`, `futex80.o`, `shared_ptr80.o`, …, plus filesystem/charconv objects; package `gcc-toolset-14-libstdc++-devel-14.2.1-11.el8_10`). Effect: symbols the GCC 14 headers/libstdc++ expect but GCC 8.5's `.so` lacks are linked statically from the nonshared archive; the `.so` provides the rest. Result: the binary's version needs stay ≤ the system's.

Control experiment (a C++20 program using `std::filesystem`, `from_chars(double)`, `std::format`, `std::thread`, `std::regex`):
- Default toolset link (`g++ -pthread`): NEEDED `libstdc++.so.6`; versions used max `GLIBCXX_3.4.22`; ran against the system 3.4.25 lib, rc 0.
- Same object linked against `/usr/lib64/libstdc++.so.6` only (`-nodefaultlibs`, no nonshared): unresolved `std::filesystem::current_path[abi:cxx11]()`, `path::_List::*`, `path::_M_split_cmpts()`, `path::operator/=`, `std::from_chars(..., double&, chars_format)`, `std::to_chars(double/float/_Float128 ...)`, `basic_string::_M_replace_cold`, `std::__throw_bad_array_new_length()` and more. This is what a user's GCC 8 link of a GCC 14-built archive would hit if the archive's objects reference them and nothing supplies them.
- `-static-libstdc++` link: no libstdc++ NEEDED; ran, rc 0.
- Note: on glibc 2.28 `-pthread` is mandatory (`pthread_create` is in libpthread); a user linking whisper objects needs `-lpthread` (build.rs already emits it; Rust std also links it).

### Which versions does the archive need?
- Real GCC 14 data point: `readelf --dyn-syms manylinux-out/dyn/libwsp_native.so` (cdylib built from the GCC 14 objects + `libomp.a`, with `libstdc++.so` linker script) lists undefined C++ symbols tagged only up to `GLIBCXX_3.4.22` (`_ZNSt6thread15_M_start_thread...@GLIBCXX_3.4.22`, `__once_proxy@3.4.11`, string `_M_construct@3.4.21`, ...) and `CXXABI_1.3.9` (`_ZdlPvm`), `CXXABI_1.3.8` (`__cxa_throw_bad_array_new_length`). Everything newer was resolved statically from `libstdc++_nonshared.a`.
- Ubuntu GCC 13 archives (undefined C++ symbols across `libwhisper/libggml*/libwsp_shim/libomp`, resolved against the host GCC 13 `libstdc++.so.6`): 122 undefined C++/cxa symbols; tag histogram: `GLIBCXX_3.4` 44, `3.4.9` 1, `3.4.11` 5, `3.4.14` 1, `3.4.15` 4, `3.4.17` 1, `3.4.18` 1, `3.4.20` 2, `3.4.21` 27, `3.4.22` 3, **`3.4.26` 14 (all `std::filesystem::*`, from ggml's `dl_load_library`/backend registry)**, **`3.4.29` 1 (`std::__throw_bad_array_new_length()`)**. That is the drift an Ubuntu-GCC-13-built archive would have on RHEL 8 (3.4.25): two tags too new. (The GCC 14 build calls `__cxa_throw_bad_array_new_length@CXXABI_1.3.8` instead, so the 3.4.29 entry is toolchain-dependent.)
- `CXXABI`: the GCC 14 build needs max 1.3.9 (system 8.5 has 1.3.11): no drift. Inference: other whisper.cpp versions / ggml features (e.g. `std::from_chars(double)`, `<print>`, `std::format`) can raise the need; it must be re-measured per release (`readelf --dyn-syms` on the final link, or `nm -u` on the archive).
- `GCC_*` from libgcc_s: `GCC_4.2.0` only (measured in q7).

### Shipping `libstdc++_nonshared.a` from build.rs
- Mechanics (inference, matches the measured control above): ship the file in the per-target tarball, emit `cargo:rustc-link-search=native=<dir>` and `cargo:rustc-link-lib=static=stdc++_nonshared` *before* `dylib=stdc++`. Rust passes `static=` libs as archives, so only referenced members are pulled. Ordering/duplicate-symbol behaviour against a user's GCC 14+ libstdc++.so (where the symbols also exist in the `.so`) was not tested: the nonshared copies would be non-versioned local definitions in the exe, so the exe uses its own copy (inference).
- Is it a known working pattern? Evidence found: it is what gcc-toolset itself does for every program built in the toolset (measured above), and Red Hat's toolset docs describe the toolset's libstdc++ as combining system `.so` with static parts (I could not fetch the Red Hat doc page: HTTP 403; this is therefore not primary-source-confirmed). I found no document recommending third parties ship and link it. Treat as inference.
- Licence: GCC Runtime Library Exception 3.1 (https://www.gnu.org/licenses/gcc-exception-3.1.html) permits propagating "a work of Target Code that combines the Runtime Library with Independent Modules" under terms of your choice, provided all Target Code was produced by an Eligible Compilation Process (GCC, or no GPL-incompatible GCC-derived tooling). The Fedora/RHEL RPM `gcc-toolset-14-libstdc++-devel` (the package owning both `libstdc++_nonshared.a` and `libstdc++.a`) lists `GPL-3.0-or-later WITH GCC-exception-3.1` among many others (`rpm -q --qf %{LICENSE}`, measured). The exception text does not say anything about redistributing the library file by itself (fetched page: "doesn't address this directly"); the question of redistributing the `.a` files alone, versus code combined with them, is **not settled by a primary source I found**. A legal review is outside this fact-finding.
- Rust-side wrinkle (inference): linking a *GCC-14 nonshared* with a user's GCC 8 libstdc++ headers is irrelevant (headers are only used at compile time, already compiled).

### Alternative: ship full `libstdc++.a` and link statically
- Viable, measured in the spike: `WSP_STATIC_CXX=1` (`static=stdc++` from `g++ -print-file-name=libstdc++.a`) in manylinux gives a cdylib/CLI with **no** GLIBCXX/CXXABI needs, +760 KB (`results/q7-manylinux-symbols.txt`, README §7), ran on Debian 11 (`results/q7-static-cxx-bullseye.txt`). Toolset `libstdc++.a` is 6.9 MB (`ls -l`); only referenced members are linked.
- My own test: a C++20 exe with `-static-libstdc++` linked and ran on the 3.4.25 system.
- The spike's README notes that the static libstdc++ needs a PIC archive "e.g. the manylinux gcc-toolset one" (the distro one on Ubuntu was not tested for PIE exes; exes do not need PIC unless PIE, which is the default on modern distros). `-static-libgcc` did not remove `libgcc_s.so.1` because Rust std links it.
- Rust specifics: `-static-libstdc++` via `RUSTFLAGS` link-args had no effect in the spike (README §7); only `cargo:rustc-link-lib=static=stdc++` plus a search path worked.
- Needs libc symbols: `libstdc++.a` still needs glibc ≥ the floor (2.28 here).

### What breaks if the app also links a dynamic libstdc++
Measured with GCC 13 (host): exe built with `-static-libstdc++ -static-libgcc` + a `libdso.so` that uses the dynamic libstdc++ (NEEDED `libstdc++.so.6`):
```
nm -D --defined-only app_static | grep -c '_ZSt\|_ZNSt\|_Zn\|_Zd'   -> 1926 libstdc++ symbols exported by the exe
LD_DEBUG=bindings: libdso.so -> ./app_static  `_ZSt4cout' [GLIBCXX_3.4]
                   libdso.so -> ./app_static  `__cxa_throw' [CXXABI_1.3]
ldd: libstdc++.so.6 is still loaded
```
Program output correct, exception thrown in the DSO was caught in the exe. So the exe's static copy interposes for the DSO (one `cout`, one `operator new`, one EH runtime) while `libstdc++.so.6` is loaded but mostly shadowed. Pitfalls (inference, not provoked): (a) if the exe's static copy is older than the `.so` and the DSO needs a newer symbol, that symbol resolves to the `.so`, giving two runtimes mixed in one process (typically works but is an ODR/ABI risk, e.g. `std::string` COW/`__cxx11` ABI, `std::locale` init); (b) the exe exports ~1900 symbols, bloating `.dynsym`; (c) global-ctor init of `ios_base::Init` happens in each copy. The reverse (everything dynamic) is the normal case and has no such mixing, but then the GLIBCXX drift above applies.
- The cdylib/CLI in the project already link libstdc++ statically (hidden by Rust's version script), so the PHP FFI side is unaffected.

## 2. libomp symbol clash

### Exported/global in a static link? (measured)
`libomp.a` (LLVM 20.1.8, `$OMP/libomp-install/lib/libomp.a`): `readelf -s` over the archive: 3311 GLOBAL DEFAULT, 60 WEAK DEFAULT, 116 WEAK HIDDEN. By name: 128 `GOMP_*`, 187 `omp*`, 655 `__kmpc*`, 565 `__kmp*`, 78 `kmp*`, 278 `_Z*`. All default-visibility (not hidden), so an executable linking it has them as ordinary globals.

Test (Ubuntu host, GCC 13, libgomp1 installed; `scratchpad/omp/`): `libfoo.so` built with `-fopenmp` (NEEDED libgomp.so.1) and `ggml.c` compiled with `-fopenmp` (undefined `GOMP_parallel`):
```
gcc main.c ggml.o libomp.a -L. -lfoo -ldl -latomic -lpthread -lstdc++ -o app1
nm -D --defined-only app1 | grep -cE 'GOMP|omp_|kmp'   -> 134      (e.g. T GOMP_alloc, GOMP_barrier, ...)
LD_DEBUG=bindings ./app1:  libfoo.so -> ./app1  normal symbol `GOMP_parallel' [GOMP_4.0]
output: foo=22 wsp=22            # both regions ran on libomp's 22 threads
```
So: yes, symbols from static libomp are exported from the exe (because a DSO on the link line references the names) and interpose over libgomp for *another library's* OpenMP code. Here it worked, but the other library's calls silently run on libomp (and its `omp_*`/ICV state), not on its own libgomp. A pure-Rust executable with no libgomp-linked DSO wouldn't export them, but a `-sys` crate that links `libgomp.so` triggers it (inference on that exact -sys setup; the mechanism is measured). The reverse (a libgomp.a symbol set defined in an exe) is the same mechanism.

### Does GCC `-fopenmp` ggml call `GOMP_*`, and libomp provides them? Yes
`nm ggml.o` shows `U GOMP_parallel`; `libomp.a` defines 128 `GOMP_*` (README §2 and above), GCC-compiled ggml linked and ran on libomp (README §2, identity matrix §4).

### `ld -r` + `objcopy` (measured, ELF)
```
ld -r ggml.o libomp.a -o merged.o                 # 1.7 MB, archive members pulled as needed
echo wsp_work > keep.txt
objcopy --keep-global-symbols=keep.txt merged.o local.o
nm local.o | grep ' [TDBRWV] '   -> only: T wsp_work     (GOMP_parallel is now 't')
ar rcs libwsp.a local.o
gcc main.c libwsp.a -L. -lfoo ... -o app2
nm -D --defined-only app2 | grep -cE 'GOMP|omp_|kmp'   -> 0
LD_DEBUG=bindings: libfoo.so -> /lib/x86_64-linux-gnu/libgomp.so.1 `GOMP_parallel'
foo=22 wsp=22 ;  with OMP_NUM_THREADS=3: foo=3 wsp=3
```
Manual references: objcopy `--keep-global-symbols=filename` ("Apply --keep-global-symbol option to each symbol listed in the file"), `--keep-global-symbol` ("Keep only symbol symbolname global. Make all other symbols local to the file"), `--localize-hidden` ("In an ELF object, mark all symbols that have hidden or internal visibility as local") — https://sourceware.org/binutils/docs/binutils/objcopy.html. `--localize-hidden` alone would not help: libomp's non-weak symbols are default visibility (116 WEAK HIDDEN only). So an allow-list (`--keep-global-symbols`) is the technique that applies; `ld -r` first is needed so that cross-object references inside libomp are resolved to the merged object's now-local symbols (inference; the measured run confirms behaviour).
- Which names to keep: the entry points the Rust crate calls (`whisper_*`, `ggml_*` if used, shim `wsp_*`). Not measured with the full whisper+ggml archives (libomp + a tiny stand-in only); with ggml's own globals made local, ggml-backend registries etc. stay internal (inference). C++ vague-linkage symbols (weak `_Z*` templates) are also affected: `--keep-global-symbol` localizes weak ones too (observed: no `w/W/v/V` left in `local.o`).
- Residual dependencies visible after the merge (`nm local.o | grep ' U '`): `dlsym`, `atexit`, `__tls_get_addr`, `pthread_*`, `__isoc23_*` (GLIBC_2.38 in the Ubuntu build; not in the manylinux one), `__addtf3`-style long-double libgcc helpers, `catopen` etc. A consumer must link `-ldl` on glibc < 2.34 (manylinux_2_28 is 2.28), `-latomic`, `-lpthread`.

### macOS equivalent (docs only, not run)
- Apple `ld(1)`: `-r` "Merges object files to produce another mach-o object file"; `-exported_symbols_list file` "contains a list of global symbol names that will remain as global symbols in the output file"; other globals become private extern (hidden); `-keep_private_externs` "Don't turn private external (aka visibility=hidden) symbols into static symbols" (https://keith.github.io/xcode-man-pages/ld.1.html, https://www.manpagez.com/man/1/ld/). Neither page says whether `-exported_symbols_list` is honoured together with `-r`: not documented, so **unverified**.
- `nmedit(1)`: `-s filename` "Leave the symbol table entries for the global symbols listed in filename global"; unlisted defined globals become static symbols (private externs for dylibs); its example runs `nmedit -s` on an object made with `ld -r` (https://keith.github.io/xcode-man-pages/nmedit.1.html). That is the documented route for object files.
- Note (inference): a libomp built by clang on macOS uses mach-o TLS and weak-import details that I did not examine.

### Pitfalls
- **Static constructors and atexit (measured):** the merged object has `_GLOBAL__sub_I_kmp_global.cpp`, `_GLOBAL__sub_I_kmp_affinity.cpp` and `.init_array`; `__kmp_internal_end_atexit` registered through `atexit`. They survive localization (made `t`). The cdylib/CLI have the same two constructors (README Q8: no AVX instructions in them). In an exe the init runs before `main`; in a Rust exe that is fine. If the archive were pulled into a user's own cdylib, atexit handlers run at `dlclose` unload (glibc `__cxa_atexit` with DSO handle) — not tested.
- **Duplicate-runtime detection (README §5d, measured):** two statically embedded libomp copies in one process abort with `OMP: Error #15: Initializing libomp.a, but found libomp.a already initialized` (exit 139); `KMP_DUPLICATE_LIB_OK=TRUE` bypasses. Localizing symbols does not remove this registration (it uses `/dev/shm/__KMP_REGISTERED_LIB_<pid>_<uid>` / env). libomp vs libgomp coexist (README §5d). So a user's exe with two crates each embedding libomp.a would hit it; one embedding libomp plus another using libgomp does not.
- **`dlsym`:** `U dlsym` remains in the merged object (libomp uses it for weak-like optional symbol lookup, e.g. `__kmp_...` hooks; in 20.x also for `pthread` hooks). Needs `-ldl` on glibc 2.28. Whether localized names affect those `dlsym(RTLD_NEXT/DEFAULT, ...)` lookups was not tested (README "Not tested" also lists `-ldl`/`-latomic` necessity).
- **Weak symbols:** 60 WEAK DEFAULT + 116 WEAK HIDDEN in the archive; `--keep-global-symbols` localizes weak ones too (observed none left). If libomp relies on user-overridable weak definitions (OMPT tool hooks are off in this build), they are now inert.
- **TLS:** `.tdata.__kmp_gtid` present in the object; relocs in libomp.a are `R_X86_64_TLSGD` only (README §2), valid in exe and shared object (contrast libgomp.a's local-exec TPOFF32, README §1).
- **Fork:** libomp fork safety measured OK (README §5c); libgomp hangs — a reason the user's exe with libgomp in another crate keeps the hang risk only for that crate's calls.

## 3. Alternative: Rust crate links the prebuilt cdylib dynamically

The cdylib already has static libstdc++ (in the `WSP_STATIC_CXX` build), libomp embedded, and 7 exported `wsp_*` symbols only (README §2: Rust version script hides the rest).

### Measured with cargo 1.100.1 (Linux)
- A `-sys`-style build.rs with `cargo:rustc-link-search=native=<dir>` + `cargo:rustc-link-lib=dylib=foo`:
  - `readelf -d`: NEEDED `libfoo.so`, no RPATH/RUNPATH.
  - Running `target/debug/cx` directly: `error while loading shared libraries: libfoo.so`.
  - **`cargo run` also fails** the same way; **`cargo test` fails** (test binary in `target/debug/build/.../out/`, same error). So cargo does not add the `native=` dir to the loader path in this setup.
- With `RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN'`: `RUNPATH [$ORIGIN]` set, but still not found because the `.so` is in the crate dir, not next to `target/debug/cx` (and test/example binaries live in `deps/`/`examples/`, so `$ORIGIN` differs per binary).
- Two-crate test (`foo-sys` build.rs emitting `cargo:rustc-link-arg=-Wl,-rpath,<abs dir>`, a separate `app` depending on it): resulting `app` has **no RUNPATH**; `link-arg` from a dependency's build script is not applied to the dependent's link. `rustc-link-arg-bins` is rejected in a lib-only package (`does not have a bin target`). Conclusion: the `-sys` crate cannot set an rpath for the user's binary by itself; the user must (via `.cargo/config.toml` rustflags, `LD_LIBRARY_PATH`, or copying).
- Per-binary relocation costs (inference): no install step in cargo, so `cargo install` of the user's app copies only the exe; the `.so` must be shipped by the app's own packaging, with rpath `$ORIGIN`/`$ORIGIN/../lib` set by the app author. macOS needs `@loader_path`/`@rpath` and an install name on the dylib (`-install_name @rpath/...`); not tested.

### How `ort` handles it (fetched source, `pykeio/ort` main)
- `ort-sys/build/main.rs`: default path downloads a **static** `onnxruntime` and `cargo:rustc-link-lib=static=onnxruntime` (so static is also ort's default; shared is for CUDA etc.). Dynamic is opt-in via `ORT_PREFER_DYNAMIC_LINK=1` (`dynamic_link.rs`).
- `copy-dylibs` (default feature of `ort`; `ort-sys/Cargo.toml`: `copy-dylibs = []`): `dynamic_link::copy_dylibs(lib_dir)` creates **symlinks** (copies on Windows without Developer Mode) of every `.so/.dll/.dylib` into `target/<profile>/`, `target/<profile>/examples`, and `target/<profile>/deps` (`std::os::unix::fs::symlink`). Doc (`docs/content/setup/cargo-features.mdx`): "creates a symlink to them in the relevant places in the target folder so they can be properly picked up by the dynamic library loader. On Linux & macOS, this creates symlinks for binary crates, examples and tests." It sets no rpath itself.
- `docs/content/setup/linking.mdx`: for compile-time dynamic linking, the user must either put libs on `LD_LIBRARY_PATH` or "use rpath": `[profile.*] rpath = true` plus `rustflags = ["-Clink-args=-Wl,-rpath,\\$ORIGIN"]` (Linux) or `-Wl,-rpath,@loader_path` (macOS) in `~/.cargo/config.toml`. It says they recommend `load-dynamic` instead.
- `load-dynamic` (`ort/Cargo.toml`: `load-dynamic = ["std", "preload-dylibs", "ort-sys/disable-linking"]`): no link-time dependency; `src/lib.rs` `setup_api()` uses `libloading` with path from `ORT_DYLIB_PATH` (default `libonnxruntime.so`/`.dylib`/`onnxruntime.dll` via the loader), or `ort::init_from(path)` programmatically. Docs: "`ORT_DYLIB_PATH` is relative to the executable. Cargo examples and tests are compiled to a different directory than binary crates: `target/<profile>/examples` and `target/<profile>/deps` respectively."
- Costs of the dlopen route for this project (inference): the crate would need its own `dlopen` loader and a way to locate/download the cdylib at runtime, or a symbol-resolving shim; the Rust side then calls `wsp_*` through function pointers; no static-link-time ABI check; `RTLD_LOCAL` keeps the embedded libomp/libstdc++ private (README §2: 0 dynamic bindings from the cdylib to GOMP/omp/kmp).

### Other consequences
- The cdylib path avoids the user-toolchain GLIBCXX and libomp-export issues entirely (static libstdc++, hidden libomp), but adds: distribution of a second artifact next to the exe, rpath/`LD_LIBRARY_PATH` handling per `cargo run`/`test`/`install`, the `cdylib` built against glibc 2.28 floor (fine), and no LTO/static dead-strip.
- Static/PIE note: a static-PIE or musl Rust exe cannot `dlopen` a glibc `.so` (inference).

## 4. docs.rs, offline builds, vendoring

- docs.rs: "Network access will not be enabled for any crate." Detect docs.rs in build.rs via the `DOCS_RS` env var (https://docs.rs/about/builds). Build dir is read-only except `OUT_DIR`; only crates-build-env system deps are available.
- ort-sys (`ort-sys/build/main.rs`): `if env::var("DOCS_RS").is_ok() || cfg!(feature = "disable-linking") { return; }` with the comment "On docs.rs, A) we don't need to link, and B) we don't have network". Docs build then works because linking is not attempted; the Rust sources compile without the library.
- Offline: `vars.rs`: `SKIP_DOWNLOAD = ["CARGO_NET_OFFLINE", "ORT_SKIP_DOWNLOAD", "ORT_OFFLINE"]`. If skipped and no lib dir: it prints `cargo:rustc-cfg=link_error_generic` and returns, deferring the error to link time "so `cargo check` still works". So `cargo build --offline` sets `CARGO_NET_OFFLINE`, hence no download attempt (note: cargo sets this env for `--offline`/`net.offline=true`, inference from ort treating it that way).
- User override: `ORT_LIB_PATH`/`ORT_LIB_LOCATION` (dir of prebuilt libs), `ORT_LIB_PROFILE`, `ORT_PREFER_DYNAMIC_LINK`, `ORT_MIRROR` (replace the base URL, same filename; `https://` only), `ORT_CXX_STDLIB`/`CXXSTDLIB` (override the C++ stdlib name emitted: `c++`, `c++_shared`, `stdc++`), `ORT_CACHE_SIZE_LIMIT`.
- Download details: `ureq` (TLS native or rustls via features), `https_only`, max 1 redirect, 30 min timeout, 1 GiB cap; SHA/HMAC verify via `VerifyReader` against `dist.hash` and fail with "hash ... does not match the expected hash"; extract to `dirs::cache_dir()/dfbin/<target>/<hash>`, fall back to `OUT_DIR`; cache pruning. 404/410/5xx get tailored messages.
- Vendoring (`cargo vendor`): it only copies crate sources; a build.rs that downloads still needs network (or the override env var pointing at a pre-fetched dir). Not tested here; stated from cargo's model (inference).
- Other prebuilt-download sys crates: only ort-sys was fetched and read. I did not verify other crates (e.g. whisper-rs builds from source via cmake; not checked).

## Commands run (for reproduction)
- `docker images` (manylinux_2_28_x86_64 present; no pulls). Containers: readelf/nm on `/usr/lib64/libstdc++.so.6`, the toolset `libstdc++.so` script, `libstdc++_nonshared.a`, test C++20 program, `rpm -q --qf '%{LICENSE}'`.
- Host: `nm`/`readelf` on `$OMP/manylinux-out/*`, on Ubuntu archives (undefined C++ symbols joined with `nm -D --with-symbol-versions` of host libstdc++), `ld -r`, `objcopy --keep-global-symbols`, `LD_DEBUG=bindings`, small cargo projects (`cargo --offline`).
- Fetched: ort-sys `build/main.rs`, `build/dynamic_link.rs`, `build/download/mod.rs`, `build/vars.rs`, `ort/Cargo.toml`, `src/lib.rs`, `docs/content/setup/{linking,cargo-features}.mdx` (raw.githubusercontent.com/pykeio/ort/main); docs.rs/about/builds; gnu.org gcc-exception-3.1; sourceware objcopy manual; Apple ld/nmedit man pages (keith.github.io/xcode-man-pages, manpagez). Not retrievable: Red Hat gcc-toolset doc (403), ort.pyke.io (403); the manylinux README and libstdc++ manual pages had nothing on the topic.
