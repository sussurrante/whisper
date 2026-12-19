# Prebuilt native binary distribution: Composer, Cargo, Go modules

Researched 2026-12-18. Shallow clones were throwaway (not kept). Nothing downloaded was executed; the one release tarball (whisper.cpp b5907) was only listed and inspected with `tar -t` and `readelf`. Paths below are relative to the named upstream repo at its 2026-12-18 HEAD. "Inference" marks anything not stated by a source.

## Bottom line

- **There is no turnkey upstream binary.** whisper.cpp `v1.9.6` (2026-11-23) has **zero release assets**. The `b*` pre-releases (e.g. `b5907`) carry attested tarballs for Linux x64/arm64 but they are CLI-oriented: 46 files, 28 MB unpacked, about 16 per-CPU backend `.so` files, test binaries and `libparakeet`. There is **no macOS dylib tarball**, only a 67 MB `xcframework.zip`. They are built on `ubuntu-22.04`, so the glibc floor is **2.34** (measured). The project must run its own build and release pipeline for 3 targets.
- **Composer's only per-platform mechanism is a plugin, a fat package, or a post-install download.** whisper.php and transformers-php use a plugin (`codewithkyrian/platform-package-installer`, type `platform-package`). It swaps the dist URL to a per-platform archive of about 8 MB, with **no checksum**. The same repo also commits every platform's libs (whisper.php `lib/` is 32 MB across 5 platforms). So a degraded install works without the plugin. Cost: users must put the plugin in `allow-plugins`, and PHP needs `ext-ffi`.
- **If the plugin is blocked** (`--no-plugins`, or not allowed in non-interactive mode), Composer installs the package from the plain dist/zipball via the default null-type `LibraryInstaller` (`composer src/Composer/Factory.php:596`, `Installer/LibraryInstaller.php:68-71`). With the whisper.php layout that still works, only heavier. A package that *depends* on the plugin being active to get its binary has no such fallback.
- **Laravel's own precedent is "Artisan command downloads binary", with no verification.** Octane's `octane:install` downloads RoadRunner and FrankenPHP from GitHub releases, `chmod 0755`, with no checksum or signature code (`octane src/Commands/Concerns/InstallsFrankenPhpDependencies.php:64-125`, `InstallsRoadRunnerDependencies.php:188-206`). An Artisan model/lib command fits the v1 "one Artisan command" bar.
- **Cargo:** two conventions. `whisper-rs-sys` vendors whisper.cpp source (1.76 MB crate) and compiles with cmake + bindgen at the user's build. That needs cmake, a C++ compiler and libclang, which breaks "no compile". `ort-sys` downloads prebuilt binaries in `build.rs` with a **hash pinned in the crate source**, a cache, `pkg-config`, env-var overrides, and a docs.rs skip. crates.io's default upload cap is **10 MiB** (per-crate overridable), so binaries can't ride in the crate.
- **Go:** the module zip limit is **500 MiB**, so committing per-platform `.a` files is permitted (go-fitz does, about 9 MB each). The strongest recent pattern (DuckDB, Nov 2026) is one Go module per platform for the native libs, hosted outside GitHub, pinned with sha256 in the root module, so `go.sum`/sumdb protect them. Even then **cgo and a C compiler are required**. The no-compiler alternative is purego (dlopen at runtime), as in `yzma`, with an explicit install step and digest check.
- **Attestation is cheap to produce and uneven to consume.** GitHub artifact attestations are a one-step addition in Actions (whisper.cpp does it) and give SLSA v1.0 Build L2. I ran `gh attestation verify` on the b5907 tarball and it passed. But none of Composer, Cargo or Go consumes attestations natively. Verification needs `gh`, or a library: Go has `sigstore-go`, PHP has `thephpf/attestation` (0.0.x) and `k2gl/sigstore-verify` 1.6.x. **Checksum pinning inside the package source gives the guarantee the ecosystems can actually enforce.**
- **Threats to the v1 bar, found in passing (owned by other tickets):**
  - PHP `ffi.enable` defaults to `preload` (FFI only in CLI or preloaded files; INI_SYSTEM). In-request FPM needs a php.ini change. Queue/Octane/CLI are unaffected. This bears directly on "no php.ini change" for the FPM path (ticket 04).
  - Upstream's x64 build uses `GGML_BACKEND_DL` with many CPU-variant `.so` files that are loaded at runtime from a directory. That shapes what "one native artefact" means (ticket 10).
  - The Linux ggml libs list `libgomp.so.1` as NEEDED and don't ship it. "Stock Linux" must provide it or the build must disable OpenMP.

## 1. Composer

### 1.1 How the reference packages do it

- **whisper.php** (`whisper-php/r`, HEAD 2025-12-11):
  - `composer.json`: `"type": "platform-package"`, requires `ext-ffi` and `codewithkyrian/platform-package-installer`. `extra.platform-urls` maps 5 platforms to `https://github.com/Codewithkyrian/whisper.php/releases/download/{version}/dist-<plat>.tar.gz|zip`.
  - Release `1.1.0` assets: `dist-linux-x86_64.tar.gz` 7.85 MB, `linux-arm64` 7.77 MB, `darwin-arm64` 8.37 MB, `darwin-x86_64` 8.50 MB, `windows-x86_64.zip` 7.54 MB, plus `platform-urls.json` (`gh release view`). The latest release is from 2024-12-14.
  - The repo **also commits the libs** (28 tracked files under `lib/`: linux-x86_64 6.2 MB, linux-arm64 5.8 MB, darwin-arm64 7.9 MB incl. Metal). `platforms.yml` lists per-platform `exclude` globs that trim the archive.
  - `src/LibraryLoader.php` loads `lib/<platform>/lib{whisper,sndfile,samplerate}.so.<ver>` via `FFI::cdef(header, path)`. It uses no download code at runtime. The README ("libraries are automatically downloaded the first time you initialize a model context", README.md:113-116) is **stale**; the download happens at install time in the plugin.
  - Bundled: whisper.cpp **1.7.2** (Oct 2024; current is 1.9.6), plus libsndfile and libsamplerate for audio input.
- **transformers-php** (`transformers-php/r`): same plugin and `platform-urls` pattern, with `shared/<plat>/lib/` (onnxruntime 1.21.0, openblas, libvips, libomp or libgomp) and per-platform `THIRD_PARTY_NOTICES.md`.
- **The installer plugin** (`pkg-installer/r/src/PlatformInstaller.php`, repo last pushed 2026-04-01):
  - A `LibraryInstaller` for type `platform-package` that overrides `download()`: it picks a URL template by platform (`Platform::findBestMatch`), fills `{version}`, HEAD-checks it with `get_headers`, and calls `$package->setDistUrl()/setDistType()` (lines 20-30, 232-248).
  - It **never sets a checksum**. Composer's `FileDownloader` verifies sha1 only if a checksum is present (`composer src/Composer/Downloader/FileDownloader.php:245`), so the downloaded archive is unverified beyond TLS.
  - `extra.plugin-modifies-downloads` and `plugin-modifies-install-path` are set (composer.json) so the plugin loads early (https://getcomposer.org/doc/articles/plugins.md).
- **Octane** (`octane/r`, HEAD 2026-12-18): not a Composer mechanism. `octane:install` asks for confirmation, queries the GitHub releases API, downloads the asset (with an optional `githubProxyPrefix`), and chmods it. It picks the `-gnu` variant by running `getconf GNU_LIBC_VERSION` (`InstallsFrankenPhpDependencies.php:64-76`). No hash check anywhere in those two files (grep for `sha|hash|verify` finds only `chmod`).

### 1.2 Plugin trust model

- `allow-plugins` "Defaults to `{}` which does not allow any plugins to be loaded" and exists to "allow only packages you trust to execute code" (https://getcomposer.org/doc/06-config.md). Non-interactive runs fail if a plugin isn't listed (https://getcomposer.org/doc/articles/plugins.md; `composer src/Composer/Plugin/PluginManager.php:791-805` explains the failure path, and `plugin-optional` can soften it).
- `--no-plugins` "disable[s] all installed plugins" (plugins.md). With the plugin disabled, the type `platform-package` is handled by the null-type default `LibraryInstaller` (Factory.php:596; `supports()` returns true when `$this->type === null`). So the package installs from its normal dist. For whisper.php that is the whole repo including all platforms' `lib/`.
- The root project must list the plugin in `allow-plugins` (whisper.php's own `composer.json` does, as a root, but consumers must too). **Consequence: a one-line `composer require` fails or prompts for the first-time user.** Inference: this is the friction the "zero setup" bar must be weighed against. A plain library package with no plugin has no such prompt.
- PIE (the PHP Foundation's extension installer, 1.4.x, https://github.com/php/pie/blob/1.4.x/docs/extension-maintainers.md): supports `download-url-method: pre-packaged-binary`, with names like `php_{Ext}-{Ver}_php{PhpVer}-{Arch}-{OS}-{Libc}-{Debug}-{TS}.zip`. The doc says it is **"not recommended"** for extensions that depend on dynamically linked libraries. On non-Windows PIE builds from source, so it needs build tools. PIE docs mention no checksum or attestation for extensions (PIE itself is attested: `gh attestation verify --owner php pie.phar`, docs/usage.md:12,46). **PIE only applies if the project ships a C extension; the FFI route doesn't use it.**

### 1.3 FFI prerequisites (cross-reference ticket 04)

`ffi.enable` default `"preload"`: "restricting it only to the CLI SAPI and preloaded files"; INI_SYSTEM, so not changeable at runtime (https://www.php.net/manual/en/ffi.configuration.php). Whether `FFI::cdef` is governed is an inference from that page; ticket 04 should confirm.

### 1.4 Options for a Composer-side design (evidence only)

| Option | Works without plugin approval | Size | Verifiable | Seen in |
|---|---|---|---|---|
| Plugin swaps dist URL per platform | no (allow-plugins) | 8 MB | only if the plugin sets a checksum (existing one doesn't) | whisper.php, transformers-php |
| Fat package, all platforms committed | yes | ~25-32 MB per install | Composer's own dist hash/lock, git history | whisper.php fallback |
| Artisan/CLI command downloads after install | yes | 8 MB | whatever the command implements | Octane |
| Separate per-platform Composer packages | no stock Composer mechanism to select by platform (inference: `platform` config only constrains PHP/ext, not OS) | | | none found |

## 2. Cargo

- **`links`/`build.rs`**: a `links = "foo"` crate must have a build script, at most one package per `links` value; `*-sys` crates "will often probe the current system for `libfoo` before resorting to building from source" and are "easily overridable" via `[target.<triple>.<links>]` config that skips the build script (https://doc.rust-lang.org/cargo/reference/build-scripts.html).
- **Size limit:** `upload_size: 10 * 1024 * 1024` default, `unpack_size` 512 MiB (`crates.io src/config/publish_limits.rs:33-35`); a crate's limit can be raised per crate (`src/controllers/krate/publish.rs:275-278`). The Cargo book's manifest page states no size limit (fetched). Not verified: the process for requesting a raise. Binaries for 3 platforms (~8 MB each compressed) can't fit in the crate.
- **whisper-rs** (`whisper-rs/r`, HEAD 2026-03-14; canonical repo now on Codeberg; v0.16.0, sys 0.15.0, published 2026-03-12, 1.76 MB):
  - `sys/Cargo.toml` `include = [... "whisper.cpp/src/**", ...]`, `links = "whisper"`, build-deps `cmake`, `bindgen`.
  - `sys/build.rs:177` returns early on `DOCS_RS`; line 181 builds with `cmake::Config`, forwarding `WHISPER_*`, `GGML_*` and `CMAKE_*` env vars (lines 279-285). `WHISPER_DONT_GENERATE_BINDINGS` skips bindgen (line 119).
  - Needs cmake, a C++ toolchain and libclang (BUILDING.md:1-5). First build is slow. There is **no prebuilt option**.
- **ort / ort-sys** (`ort/r`, 2.0.0-rc.15, published 2026-10-19, still a release candidate after about 3 years):
  - Default features include `download-binaries` (`Cargo.toml:52`). `build.rs` flow (`ort-sys/build/main.rs`): skip on `DOCS_RS` or `disable-linking` (27-35); `pkg-config` attempt if the feature is on (37-40); user-provided `ORT_LIB_PATH` (`vars.rs:5`); else download.
  - The download is cached under the OS cache dir `dfbin/<target>/<hash>` (main.rs:123), verified against a **hash compiled into the crate** (`download/resolve.rs:9,34`; mismatch error at main.rs:153-159), and honours a mirror and offline switches (`CARGO_NET_OFFLINE`, `ORT_SKIP_DOWNLOAD`, `ORT_OFFLINE`, vars.rs:11). The crate itself is only 59 KB.
  - The "hash in the crate" approach means the trust anchor is crates.io (and its `Cargo.lock` checksum), not the download host.
- **Inference:** the three-way split (system lib via pkg-config / prebuilt download / source build) is the established `-sys` convention. Cargo has no native "per-platform binary dependency" mechanism, so the download-in-`build.rs` approach carries the usual drawbacks: sandboxed/offline CI, docs.rs, `cargo vendor` users.

## 3. Go modules

- **Limits** (https://go.dev/ref/mod, "File path and size constraints"): module zip ≤ **500 MiB** and ≤ 500 MiB uncompressed; `go.mod` and `LICENSE` ≤ 16 MiB. `vendor/` dirs and nested modules (subdirs with `go.mod`) are excluded from the zip. Committed `.a` files are therefore allowed, but every consumer downloads all platforms unless split into modules.
- **go-fitz** (`gen2brain/go-fitz`): commits `libs/libmupdf_<os>_<arch>.a` of 6.9-9.5 MB each (darwin_arm64 6.9 MB, linux_amd64 9.4 MB, linux_arm64 9.4 MB, plus musl, Android, Haiku). It also offers a `nocgo` purego path that loads a shared `libmupdf` at runtime (README lines 9-24).
- **duckdb-go-bindings** (`duckdb/duckdb-go-bindings`, v0.20001.0, 2026-11-21): the root `go.mod` requires five per-platform modules `go.duckdb.org/libduckdb/<os>-<arch> v0.20001.0` (darwin-amd64/arm64, linux-amd64/arm64, windows-amd64). README: "The native libraries are published as one Go module per platform, outside this repository: their static archives exceed GitHub's file size limit." `duckdb-release.json` pins the build, the module version and upstream tarball sha256 per platform. A `brood` tool packages, pins and uploads to an R2 bucket, and the CI refuses to republish existing bytes.
  - `cgo.go` blank-imports a `.../include` package so `go mod vendor` keeps the headers.
  - README: "`CGO_ENABLED=1` is required, and your system needs a C compiler." Builders that restrict module downloads "must allow" the new origin.
  - Earlier versions (v0.1.x) used in-repo per-platform submodules; the history shows the project tried both.
- **yzma** (`hybridgroup/yzma`, HEAD 2026-12-18): Go + purego/ffi, no cgo (README:12). `yzma install --lib <path>` or `download.Install(...)` fetches llama.cpp builds. `pkg/download/doc.go` documents sha256 verification against the release's digest manifest and states the limit: "Every digest above comes from the same site that serves the asset... the check catches a corrupted download, but not a deliberately replaced one." The remedy is pinning the manifest digest in the consuming program's release (`Version: "b10785@sha256:..."`). Also `VerifyRequired` policy.
- **Not found:** a well-known Go project using `//go:embed` + extract-to-cache + dlopen. A GitHub code search for `purego.Dlopen` with `go:embed` returned nothing, and general search found only purego's own docs (https://pkg.go.dev/github.com/ebitengine/purego; v0.11.3, pushed 2026-12-18). Treat the embed pattern as plausible but unevidenced; its limit is the 500 MiB zip cap and the embedded binary's size in every consumer's executable.
- **Integrity:** Go's checksum database (`GOSUMDB=sum.golang.org`, `GONOSUMDB`/`GOPRIVATE` bypass) verifies module zips, so binaries shipped as modules inherit tamper evidence. Runtime downloads (yzma-style) do not.

## 4. Cross-cutting

### 4.1 CI runners (https://docs.github.com/en/actions/reference/runners/github-hosted-runners)
Free and unlimited on public repos: Linux x64 `ubuntu-22.04/24.04/26.04`, Linux arm64 `ubuntu-22.04-arm`, `ubuntu-24.04-arm`, `ubuntu-26.04-arm`; macOS arm64 `macos-latest`, `macos-15`, `macos-26`. Intel macOS (`macos-15-intel`, `macos-26-intel`) also listed. The v1 matrix (linux x64/arm64, macOS arm64) is fully covered with native runners, so no cross-compile is needed. Private repo billing not checked.

### 4.2 glibc / libstdc++ / OpenMP floor
- **Measured** from `readelf -V` on shipped files (static inspection):

| Artefact | Max GLIBC | Max GLIBCXX | Notes |
|---|---|---|---|
| whisper.php 1.7.2 linux-x86_64 `libwhisper/libggml` | 2.27 | 3.4.22 | built in `linux-Dockerfile` `FROM ubuntu:18.04`, with `patchelf`; `libggml.so` NEEDED `libgomp.so.1` |
| whisper.php linux-arm64 | 2.29 | 3.4.22 | |
| whisper.cpp b5907 `ubuntu-x64` backends | **2.34** | 3.4.29 | built on `ubuntu-22.04` (release.yml); most backend `.so` NEEDED `libgomp.so.1`; `libwhisper.so.1.9.6` itself needs only 2.32 |

  Ubuntu 22.04 = glibc 2.35, so 2.34 means Debian 12+, Ubuntu 22.04+, RHEL 9+. **Excluded: Debian 11 and Ubuntu 20.04 (2.31), RHEL 8 (2.28)** (inference from distro versions, not fetched). To go lower, build in an old-glibc container like whisper.php does (Ubuntu 18.04, which is EOL; a manylinux-style image is the usual modern route, not researched).
- **Open dependency:** `libgomp.so.1` is not bundled in either case. whisper.cpp exposes `GGML_OPENMP` ON by default (`wcpp/r ggml/CMakeLists.txt:250`) and `GGML_CPU_ALL_VARIANTS`/`GGML_BACKEND_DL`/`GGML_NATIVE` options (lines 86, 122-123, 183). Inference: building with `GGML_OPENMP=OFF` removes the libgomp dependency at some speed cost; not benchmarked here. Whether `php:*-cli` images ship libgomp wasn't confirmed (the docker-library Dockerfile installs `$PHPIZE_DEPS` including gcc, which on Debian depends on libgomp1 — inference only).
- Portable x86-64: upstream uses `GGML_NATIVE=OFF` plus `GGML_CPU_ALL_VARIANTS=ON` + `GGML_BACKEND_DL=ON` on x64 so one build picks AVX2/AVX512 etc. at runtime, and `GGML_CPU_ARM_ARCH=armv8-a` on arm64 (`release.yml:121-123,178-180`). A single FFI-loadable `libwhisper` therefore comes with a directory of backend `.so` files that ggml discovers at runtime (inference from `GGML_BACKEND_DIR` doc line, ggml/CMakeLists.txt:87).

### 4.3 macOS
- Apple Silicon needs arm64 code to be signed at least ad hoc ("Code has to be at least ad-hoc signed", Apple DTS Quinn, https://developer.apple.com/forums/thread/706437). The linker ad-hoc signs by default (general knowledge; Apple's page didn't load).
- Library validation: "the trusted execution system only allows the process to load code signed by Apple or with the same Team ID as the executable", enabled by the Hardened Runtime (same thread). So a hardened-runtime PHP/Go host would reject a third-party ad-hoc dylib. Whether Homebrew, Herd or Laravel Valet PHP builds use hardened runtime is **not confirmed**; no issue about this was found in transformers-php (searched "Herd": 2 unrelated closed issues).
- Quarantine: Gatekeeper's notarization check depends on the quarantine flag set by browsers. A forum participant (not Apple staff) states curl sets none (https://developer.apple.com/forums/thread/706273); web search results say the same for Unix tools generally. Inference: files fetched by PHP/Composer/Cargo/Go are not quarantined, so notarization is likely not needed for a library loaded by a non-hardened host. **Apple's own notarization docs didn't load via the fetch tool, so notarization requirements for bare dylibs are unconfirmed here.** whisper.php's darwin dylibs are universal x86_64+arm64 Mach-O (checked with `file`); their signing state wasn't inspected.

### 4.4 Attestation, signing, provenance
- **GitHub artifact attestations:** `actions/attest@v4` with `id-token: write`, `contents: read`, `attestations: write`; verify with `gh attestation verify <file> -R org/repo` (https://docs.github.com/en/actions/security-for-github-actions/using-artifact-attestations/using-artifact-attestations-to-establish-provenance-for-builds). SLSA v1.0 Build L2 by themselves, L3 with a reusable workflow; public repos use the Sigstore public-good instance with a public transparency log, private repos use GitHub's instance with no transparency log (https://docs.github.com/en/actions/concepts/security/artifact-attestations). The docs say attestations are "not a guarantee that an artifact is secure". Plan/visibility limits weren't stated on the pages fetched, so treat as unconfirmed.
- **Offline verification:** `gh attestation download` + `gh attestation trusted-root` + `gh attestation verify --bundle ... --custom-trusted-root ...` (https://docs.github.com/en/actions/how-tos/secure-your-work/use-artifact-attestations/verify-attestations-offline). The page describes only the `gh` CLI. The trusted root "has no built-in expiration date" and you "won't know about key revocations".
- **Real-world check:** I ran `gh attestation verify whisper-bin-ubuntu-x64.tar.gz -R ggml-org/whisper.cpp` on the b5907 tarball. It succeeded; the certificate shows `buildSignerURI` `.../.github/workflows/release.yml@refs/heads/master`. whisper.cpp's release job has `permissions: id-token: write, attestations: write` and `uses: actions/attest@... subject-path: 'release/*'` (release.yml:28-31, 898-900).
- **Library support for in-process verification:**
  - Go: `sigstore-go`, official (https://pkg.go.dev/github.com/sigstore/sigstore-go; per search result, verifies bundles against a trusted root and an expected identity).
  - Rust: several crates (`sigstore-verify`, `sigstore-verification`), maturity not assessed.
  - PHP: `thephpf/attestation` 0.0.10 (2026-12-08, PHP Foundation-linked author, 47k installs, requires `composer/composer`, optional ext-sodium/openssl/gmp; https://root.packagist.org/packages/thephpf/attestation), `k2gl/sigstore-verify` 1.6.2 (2026-12-17, 2.8k installs, requires ext-openssl, phpseclib; https://packagist.org/packages/k2gl/sigstore-verify). Pre-1.0 or very new; adopting one adds a Composer dependency.
- **Checksum pinning:** `ort-sys` (hash in crate), DuckDB (`duckdb-release.json` sha256 + Go sumdb), yzma (manifest digest pinned in consuming program) all place the expected digest in artefacts shipped through the package registry rather than next to the binary. The yzma doc states the reason outright (above). The Composer plugin route currently does neither.
- **cosign** was not researched beyond appearing in search results; GitHub's own docs route verification through `gh`.

### 4.5 Reproducible builds
- `SOURCE_DATE_EPOCH` is the standard timestamp control (https://reproducible-builds.org/docs/source-date-epoch/). No source found claiming whisper.cpp, whisper-rs or the surveyed projects ship bit-for-bit reproducible binaries; whisper.cpp release builds use ccache and a floating `ubuntu-22.04` image (release.yml:100-110), which suggests they are not (inference). Attestation gives provenance rather than reproducibility.

### 4.6 Licence-notice obligations
- whisper.cpp/ggml: MIT, "Copyright (c) 2023-2026 The ggml authors" (`wcpp/r LICENSE:1-4`). Redistributing binaries needs the copyright and permission notice; the upstream release workflow copies `LICENSE` into `build/bin/` (release.yml, "Pack artifacts" step).
- transformers-php ships a `THIRD_PARTY_NOTICES.md` per platform, listing licences including libsndfile **LGPL 2.1**, glib/fribidi LGPLv3, OpenMP MIT. whisper.php bundles libsndfile and libsamplerate too. LGPL redistribution of a dynamically loaded `.so` is the standard compliant shape (legal inference, not legal advice). A design that avoids libsndfile and libgomp also avoids these notices (ticket 06 decides audio).
- whisper-rs is "Unlicense", not MIT, for its own code (`Cargo.toml`), irrelevant to redistribution of whisper.cpp inside it.

### 4.7 Where Windows, musl, GPU would change the answer (not researched in depth)
- **Windows:** whisper.php and PIE both need separate DLL handling (`SetDllDirectory` in `LibraryLoader.php`; PIE can't build DLLs). A Windows target would add a runner and zip format.
- **musl/Alpine:** upstream ships no musl artefact; PIE encodes `libc` (glibc/musl) in its naming, and Octane picks `-gnu` via `getconf`, which indicates the ecosystem distinguishes them. The glibc-only v1 stance means Alpine PHP images (common in Laravel Docker) fall outside; the failure mode when users hit it is a design question.
- **GPU:** upstream's release has CUDA zips of 437-767 MB (Windows) — far beyond Composer-friendly and over crates.io's 10 MiB; GPU would force a download-at-runtime channel regardless of language.

## Open / unconfirmed

- Whether `FFI::cdef` is blocked in FPM under `ffi.enable=preload` (page implies the whole FFI class; ticket 04).
- Apple notarization/Gatekeeper rules for bare dylibs: official page didn't load; only forum evidence. Hardened-runtime status of Homebrew/Herd/Valet PHP unknown.
- Whether `libgomp1`/`libstdc++6` are present on `php:*-cli` Docker images and typical Forge/Ploi servers; whether `GGML_OPENMP=OFF` has a meaningful speed cost.
- Whether Packagist or Composer enforce any size limit on `dist` or fat repos (not investigated); Packagist builds dist from the git tag zipball.
- Plan/visibility limits of GitHub artifact attestations; cosign vs `gh` for the three consumers.
- The manylinux-style container approach for glibc 2.17-2.28 builds with a current compiler (whisper.cpp needs C++17 / GCC ≥ 9? not checked).
- Whether any real Go project uses `go:embed` + extract + purego dlopen.
- Reproducibility of whisper.cpp builds; Windows ARM; whether the per-CPU-variant backend directory can be reduced for a single-artefact FFI design.
- Whether whisper.cpp's `b*` attested tarballs could be consumed *directly* (pinned by digest, with attestation verified in CI at project release time, then re-published under the project's own release). That would skip the build matrix for Linux but not for macOS (no dylib tarball) and would inherit upstream's glibc 2.34 floor and test-binary bulk. This is an option for ticket 10/11, not a recommendation.
