//! Builds whisper.cpp at the pinned source commit (ADR 0002) and the C shim.
//!
//! The source is never vendored or downloaded here: `cargo xtask core fetch` puts it in the
//! cache (`<cache>/engine/<commit>`), and this script refuses any tree that is not exactly
//! the pinned commit. One static build, one ISA baseline per target (ADR 0005).
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

// The one ISA table (ADR 0005): the same file drives the core's self-check and `info`.
#[allow(dead_code)]
#[path = "src/isa.rs"]
mod isa;

// The download of the prebuilt core (ADR 0006), the route of a crate from crates.io.
#[path = "fetch_core.rs"]
mod fetch_core;

// The partial link (ADR 0006), shared with `xtask`, which checks it and builds wrong ones.
#[path = "partial_link.rs"]
mod partial_link;

/// The macOS deployment target (ADR 0005).
const MACOS_DEPLOYMENT_TARGET: &str = "11.0";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=engine.pin");
    println!("cargo:rerun-if-changed=libomp.pin");
    println!("cargo:rerun-if-changed=shim/shim.cpp");
    println!("cargo:rerun-if-changed=fetch_core.rs");
    println!("cargo:rerun-if-changed=core-pin.json");
    for v in [
        "SUSSURRANTE_WHISPER_CACHE_DIR",
        "SUSSURRANTE_WHISPER_ENGINE_DIR",
        "SUSSURRANTE_WHISPER_CHECK_ONLY",
        "SUSSURRANTE_WHISPER_OPENMP",
        "SUSSURRANTE_WHISPER_LIB_PATH",
        "SUSSURRANTE_WHISPER_MIRROR",
        "SUSSURRANTE_WHISPER_TEST_PIN",
        "DOCS_RS",
        "CARGO_NET_OFFLINE",
        "HOME",
    ] {
        println!("cargo:rerun-if-env-changed={v}");
    }

    let pin = fs::read_to_string("engine.pin").expect("engine.pin");
    let commit = pin_value(&pin, "commit");
    println!("cargo:rustc-env=WHISPER_ENGINE_COMMIT={commit}");

    // `cargo check` and `cargo clippy` don't link, so they need neither the source nor a
    // build. A real build with this set fails at link time, loudly.
    // docs.rs has no network and links nothing.
    if env::var_os("DOCS_RS").is_some() {
        println!("cargo:rustc-env=WHISPER_ENGINE_SRC=");
        return;
    }
    if env::var_os("SUSSURRANTE_WHISPER_CHECK_ONLY").is_some() {
        // A release artefact without the engine would be a library full of undefined symbols.
        assert!(
            env::var("PROFILE").as_deref() != Ok("release"),
            "SUSSURRANTE_WHISPER_CHECK_ONLY is for cargo check and clippy: it can't build a release"
        );
        println!("cargo:rustc-env=WHISPER_ENGINE_SRC=");
        return;
    }

    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let target = isa::target_for(&os, &arch).unwrap_or_else(|| {
        panic!(
            "platform_unsupported: the Native core has no target for {os}/{arch} (ADR 0005: \
             Linux x86-64, Linux arm64, macOS arm64)"
        )
    });
    let macos = os == "macos";
    if macos {
        // cc and cmake read it; the deployment target is part of the target's identity.
        env::set_var("MACOSX_DEPLOYMENT_TARGET", MACOS_DEPLOYMENT_TARGET);
    }

    // The consumer's route (ADR 0006, what the Rust crate's build script does): link a
    // prebuilt `libwsp_engine.a` (the one partially linked object) and build nothing.
    if let Some(dir) = env::var_os("SUSSURRANTE_WHISPER_LIB_PATH") {
        let dir = PathBuf::from(dir);
        let archive = dir.join("libwsp_engine.a");
        assert!(
            archive.exists(),
            "SUSSURRANTE_WHISPER_LIB_PATH={}: no libwsp_engine.a there",
            dir.display()
        );
        println!("cargo:rerun-if-changed={}", archive.display());
        println!("cargo:rustc-env=WHISPER_ENGINE_SRC=");
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-lib=static=wsp_engine");
        system_libs(macos, true);
        return;
    }

    // Outside this repository (a crate from crates.io, with no `xtask` beside it) nothing is
    // built: the pinned static archive of the core release is downloaded and linked.
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    if !manifest.join("../xtask/Cargo.toml").exists() {
        return link_prebuilt(&manifest, target.id, macos);
    }

    let openmp = openmp_enabled();
    let libomp = if openmp {
        Some(build_libomp(
            &pin_value(&pin_text("libomp.pin"), "version"),
            macos,
        ))
    } else {
        None
    };

    let src = engine_dir(&commit);
    assert_pinned(&src, &commit);
    assert_header(&src, &pin_value(&pin, "header_sha256"));
    // Any change inside the engine tree rebuilds it (cargo scans the directory's mtimes).
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rustc-env=WHISPER_ENGINE_SRC={}", src.display());

    let mut cfg = cmake::Config::new(&src);
    // Always Release: the cmake crate would otherwise follow the Rust profile.
    cfg.profile("Release")
        .define("BUILD_SHARED_LIBS", "OFF")
        // The version string never identifies a commit; the pin is the asserted commit.
        .define("WHISPER_BUILD_IS_DEV", "OFF")
        .define("WHISPER_BUILD_EXAMPLES", "OFF")
        .define("WHISPER_BUILD_TESTS", "OFF")
        .define("WHISPER_BUILD_SERVER", "OFF")
        .define("WHISPER_SDL2", "OFF")
        .define("GGML_NATIVE", "OFF")
        .define("GGML_BACKEND_DL", "OFF")
        .define("GGML_CPU_ALL_VARIANTS", "OFF")
        // ggml is compiled with the host compiler's OpenMP (calls into the GOMP ABI), then
        // linked against LLVM's libomp, which provides those entry points (ADR 0004).
        // On macOS Apple clang has no `-fopenmp` and ggml's `find_package(OpenMP)` can't find
        // a static runtime, so there the flags are passed by hand (below).
        .define("GGML_OPENMP", if openmp && !macos { "ON" } else { "OFF" })
        .define("GGML_METAL", "OFF")
        .define("GGML_BLAS", "OFF")
        .define("GGML_ACCELERATE", "OFF")
        .define("CMAKE_POSITION_INDEPENDENT_CODE", "ON");

    if macos {
        cfg.define("CMAKE_OSX_DEPLOYMENT_TARGET", MACOS_DEPLOYMENT_TARGET)
            .define("CMAKE_OSX_ARCHITECTURES", "arm64");
        if let Some(libomp) = &libomp {
            // `-Xpreprocessor -fopenmp` makes Apple clang emit the `__kmpc_*` calls and read
            // `omp.h`, which our own libomp build installs; the runtime is linked later,
            // from the merged archive. ggml's own OpenMP switch is `GGML_USE_OPENMP`.
            let flags = format!(
                "-fno-common -Xpreprocessor -fopenmp -I{} -DGGML_USE_OPENMP",
                libomp.join("include").display()
            );
            cfg.define("CMAKE_C_FLAGS", &flags)
                .define("CMAKE_CXX_FLAGS", &flags);
        }
    }

    match target.compiler_arch {
        // arm64: one `-march` that is exactly the baseline (ADR 0005), on macOS too, so the
        // kernels (and the goldens) don't move with the runner's compiler default.
        Some(march) => {
            cfg.define("GGML_CPU_ARM_ARCH", march);
        }
        None => {
            // The x86-64 ISA baseline is this explicit list, not -march=x86-64-v3, which would
            // also allow BMI1, LZCNT and MOVBE and could move the goldens (ADR 0005).
            for on in [
                "GGML_SSE42",
                "GGML_AVX",
                "GGML_AVX2",
                "GGML_FMA",
                "GGML_F16C",
                "GGML_BMI2",
            ] {
                cfg.define(on, "ON");
            }
            for off in [
                "GGML_AVX_VNNI",
                "GGML_AVX512",
                "GGML_AVX512_VBMI",
                "GGML_AVX512_VNNI",
                "GGML_AVX512_BF16",
                "GGML_AMX_TILE",
                "GGML_AMX_INT8",
                "GGML_AMX_BF16",
            ] {
                cfg.define(off, "OFF");
            }
        }
    }

    let dst = cfg.build();
    for d in ["lib", "lib64"] {
        let p = dst.join(d);
        if p.exists() {
            println!("cargo:rustc-link-search=native={}", p.display());
        }
    }

    let mut shim = cc::Build::new();
    if openmp {
        shim.define("WSP_OPENMP", "1");
        match (&libomp, macos) {
            (Some(libomp), true) => {
                shim.flag("-Xpreprocessor")
                    .flag("-fopenmp")
                    .include(libomp.join("include"));
            }
            _ => {
                shim.flag("-fopenmp");
            }
        }
    }
    shim.cpp(true)
        .std("c++17")
        .file("shim/shim.cpp")
        .include(src.join("include"))
        .include(src.join("ggml/include"))
        .opt_level(2)
        // Not linked on its own: it goes into the partially linked object.
        .cargo_metadata(false)
        .compile("wsp_shim");

    // One object (ADR 0006): whisper.cpp, ggml, libomp's objects and, on Linux, the compiler's
    // static libstdc++ and libgcc, partially linked, with only the shim's C symbols global.
    // The consumer's link line then has nothing to order, nothing to capture and no
    // `GLIBCXX` to meet.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let inputs = partial_link::Inputs {
        shim: out.join("libwsp_shim.a"),
        engine: ["whisper", "ggml", "ggml-cpu", "ggml-base"]
            .iter()
            .map(|l| find_lib(&dst, l))
            .collect(),
        libomp: libomp.as_ref().map(|dir| find_lib(dir, "omp")),
        runtime: if macos {
            vec![]
        } else {
            vec![static_libstdcxx(), libgcc()]
        },
    };
    fs::write(out.join("wsp_inputs.txt"), inputs.to_text()).unwrap();
    let flavor = if macos {
        partial_link::Flavor::MachO
    } else {
        partial_link::Flavor::Elf
    };
    let linked = partial_link::partial_link(
        &inputs,
        partial_link::Variant::Shipped,
        flavor,
        &out.join("partial-link"),
    )
    .unwrap_or_else(|e| panic!("the partial link failed: {e}"));
    // Plain output (cargo shows it with -vv and in the build script's output file).
    for l in linked.log.lines() {
        println!("partial link: {l}");
    }
    assert!(
        linked.problems.is_empty(),
        "the partially linked object is wrong (ADR 0006): {}",
        linked.problems.join("; ")
    );
    fs::copy(&linked.archive, out.join("libwsp_engine.a")).unwrap();
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=wsp_engine");
    system_libs(macos, openmp);
}

fn link_prebuilt(manifest: &Path, target: &str, macos: bool) {
    println!("cargo:rustc-env=WHISPER_ENGINE_SRC=");
    let pin_path = match env::var_os("SUSSURRANTE_WHISPER_TEST_PIN").filter(|p| !p.is_empty()) {
        // Tests only, and only a file under the temp directory (as in the PHP SDK): a pin
        // from the environment would otherwise remove the hash defence.
        Some(p) => {
            let p = fs::canonicalize(p).expect("SUSSURRANTE_WHISPER_TEST_PIN");
            let temp = fs::canonicalize(env::temp_dir()).expect("the temp directory");
            assert!(
                p.starts_with(temp),
                "SUSSURRANTE_WHISPER_TEST_PIN must be a file under the temp directory"
            );
            p
        }
        None => manifest.join("core-pin.json"),
    };
    let pin = fs::read_to_string(&pin_path).unwrap_or_else(|e| {
        panic!(
            "core_not_installed: {}: {e}. This crate pins no core release; set \
             SUSSURRANTE_WHISPER_LIB_PATH to a directory holding libwsp_engine.a",
            pin_path.display()
        )
    });
    let mirror = env::var("SUSSURRANTE_WHISPER_MIRROR").ok();
    let dir = fetch_core::fetch(&fetch_core::Request {
        pin: &pin,
        version: &env::var("CARGO_PKG_VERSION").unwrap(),
        target,
        mirror: mirror.as_deref().filter(|m| !m.is_empty()),
        offline: env::var("CARGO_NET_OFFLINE").is_ok_and(|v| v != "false" && v != "0"),
        out: &PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("prebuilt"),
    })
    .unwrap_or_else(|e| panic!("the download of the Native core failed: {e}"));
    let Some(dir) = dir else {
        println!(
            "cargo:warning=offline: the Native core was not downloaded, so linking will fail; \
             set SUSSURRANTE_WHISPER_LIB_PATH"
        );
        return;
    };
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=wsp_engine");
    system_libs(macos, true);
}

/// What the object leaves to the system. macOS: the system libc++ (ADR 0006: only libomp is
/// embedded); libSystem has dl and pthread. Linux: libstdc++ and libgcc's helpers are inside
/// the object; libgcc_s stays dynamic (Rust's std links it).
fn system_libs(macos: bool, openmp: bool) {
    if macos {
        println!("cargo:rustc-link-lib=dylib=c++");
    } else {
        // libomp loads optional tools and reads the affinity through dl; it is in glibc.
        let system: &[&str] = if openmp {
            &["m", "pthread", "dl"]
        } else {
            &["m", "pthread"]
        };
        for l in system {
            println!("cargo:rustc-link-lib=dylib={l}");
        }
    }
}

/// The compiler's `libstdc++.a` (a static libstdc++ in every Linux build: ADR 0005).
fn static_libstdcxx() -> PathBuf {
    compiler_file(
        "libstdc++.a",
        "install the static libstdc++ (libstdc++-dev on Debian/Ubuntu, libstdc++-static elsewhere)",
    )
}

/// The compiler's `libgcc.a`: the helpers its own code calls (outline atomics on arm64 with
/// GCC 10 and later, `__popcountdi2`, 128-bit float), which an older libgcc on the user's
/// machine may lack.
fn libgcc() -> PathBuf {
    compiler_file(
        "libgcc.a",
        "install the compiler's libgcc development files",
    )
}

fn compiler_file(name: &str, hint: &str) -> PathBuf {
    let cxx = cc::Build::new().cpp(true).get_compiler();
    let o = cxx
        .to_command()
        .arg(format!("-print-file-name={name}"))
        .output()
        .expect("the C++ compiler");
    let path = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
    assert!(
        path.is_absolute() && path.exists(),
        "{name} not found (the C++ compiler says `{}`): {hint}",
        path.display()
    );
    path
}

fn openmp_enabled() -> bool {
    match env::var("SUSSURRANTE_WHISPER_OPENMP").as_deref() {
        Ok("off") => false,
        Ok("on") | Err(_) => true,
        Ok(other) => panic!("SUSSURRANTE_WHISPER_OPENMP is `on` or `off`, not `{other}`"),
    }
}

fn pin_text(name: &str) -> String {
    fs::read_to_string(name).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn cache_root() -> PathBuf {
    match env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => PathBuf::from(c),
        None => {
            PathBuf::from(env::var_os("HOME").expect("HOME")).join(".cache/sussurrante-whisper")
        }
    }
}

fn sha256_hex(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let bytes = fs::read(path)
        .unwrap_or_else(|e| panic!("{}: {e}: run `cargo xtask core fetch`", path.display()));
    Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Build LLVM's libomp as a static, position-independent archive from the pinned release
/// tarballs, with the host compiler (no clang needed). Returns the install prefix.
/// The tarballs are verified against `libomp.pin` here, on every build, and extracted into
/// the build directory: a standalone build wants the release's `cmake` modules beside `openmp`.
fn build_libomp(version: &str, macos: bool) -> PathBuf {
    let pin = pin_text("libomp.pin");
    let dir = cache_root().join("libomp").join(version);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("libomp-src");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).unwrap();
    for (name, key) in [("openmp", "openmp_sha256"), ("cmake", "cmake_sha256")] {
        let tarball = dir.join(format!("{name}-{version}.src.tar.xz"));
        println!("cargo:rerun-if-changed={}", tarball.display());
        assert_eq!(
            sha256_hex(&tarball),
            pin_value(&pin, key),
            "{} does not match libomp.pin",
            tarball.display()
        );
        let ok = Command::new("tar")
            .arg("-xJf")
            .arg(&tarball)
            .arg("-C")
            .arg(&out)
            .status()
            .expect("tar (with xz) is needed to unpack libomp")
            .success();
        assert!(ok, "could not unpack {}", tarball.display());
    }
    fs::rename(out.join(format!("cmake-{version}.src")), out.join("cmake"))
        .expect("the cmake tarball");
    let src = out.join(format!("openmp-{version}.src"));

    let mut cfg = cmake::Config::new(&src);
    cfg.out_dir(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("libomp-build"))
        .profile("Release")
        .define("LIBOMP_ENABLE_SHARED", "OFF")
        .define("CMAKE_POSITION_INDEPENDENT_CODE", "ON")
        .define("OPENMP_STANDALONE_BUILD", "ON")
        .define("OPENMP_ENABLE_LIBOMPTARGET", "OFF")
        .define("OPENMP_ENABLE_OMPT_TOOLS", "OFF")
        .define("LIBOMP_OMPT_SUPPORT", "OFF")
        .define("LIBOMP_OMPD_SUPPORT", "OFF")
        .define("LIBOMP_INSTALL_ALIASES", "OFF");
    if macos {
        // (No -fno-common here: libomp's `.gomp_critical_user_*` locks stay common with it, and
        // `partial_link.rs` defines them instead.)
        cfg.define("CMAKE_OSX_DEPLOYMENT_TARGET", MACOS_DEPLOYMENT_TARGET)
            .define("CMAKE_OSX_ARCHITECTURES", "arm64");
    }
    cfg.build()
}

fn find_lib(prefix: &Path, name: &str) -> PathBuf {
    ["lib", "lib64"]
        .iter()
        .map(|d| prefix.join(d).join(format!("lib{name}.a")))
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("lib{name}.a not found under {}", prefix.display()))
}

fn pin_value(pin: &str, key: &str) -> String {
    pin.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_else(|| panic!("engine.pin has no `{key}`"))
}

fn engine_dir(commit: &str) -> PathBuf {
    if let Some(d) = env::var_os("SUSSURRANTE_WHISPER_ENGINE_DIR") {
        return PathBuf::from(d);
    }
    let cache = match env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR") {
        Some(c) => PathBuf::from(c),
        None => {
            PathBuf::from(env::var_os("HOME").expect("HOME")).join(".cache/sussurrante-whisper")
        }
    };
    cache.join("engine").join(commit)
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn assert_pinned(src: &Path, commit: &str) {
    assert!(
        src.join("include/whisper.h").exists(),
        "whisper.cpp source not found at {}: run `cargo xtask core fetch`",
        src.display()
    );
    let head = git(src, &["rev-parse", "HEAD"]);
    assert_eq!(
        head,
        commit,
        "whisper.cpp source at {} is not the pinned commit",
        src.display()
    );
    let dirty = git(src, &["status", "--porcelain", "--untracked-files=no"]);
    assert!(
        dirty.is_empty(),
        "whisper.cpp source at {} has local changes:\n{dirty}",
        src.display()
    );
}

/// The size assertions miss a same-size or padding-only layout change, so the header that
/// declares the structs is pinned by hash too.
fn assert_header(src: &Path, expected: &str) {
    use sha2::{Digest, Sha256};
    let bytes = fs::read(src.join("include/whisper.h")).expect("whisper.h");
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        got, expected,
        "include/whisper.h differs from the pinned one: review the Decoding profile (ADR 0010), then update engine.pin"
    );
}
