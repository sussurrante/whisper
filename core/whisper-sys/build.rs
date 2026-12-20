//! Builds whisper.cpp at the pinned source commit (ADR 0002) and the C shim.
//!
//! The source is never vendored or downloaded here: `cargo xtask core fetch` puts it in the
//! cache (`<cache>/engine/<commit>`), and this script refuses any tree that is not exactly
//! the pinned commit. One static build, one ISA baseline per target (ADR 0005).
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=engine.pin");
    println!("cargo:rerun-if-changed=libomp.pin");
    println!("cargo:rerun-if-changed=shim/shim.cpp");
    for v in [
        "SUSSURRANTE_WHISPER_CACHE_DIR",
        "SUSSURRANTE_WHISPER_ENGINE_DIR",
        "SUSSURRANTE_WHISPER_CHECK_ONLY",
        "SUSSURRANTE_WHISPER_OPENMP",
        "HOME",
    ] {
        println!("cargo:rerun-if-env-changed={v}");
    }

    let pin = fs::read_to_string("engine.pin").expect("engine.pin");
    let commit = pin_value(&pin, "commit");
    println!("cargo:rustc-env=WHISPER_ENGINE_COMMIT={commit}");

    // `cargo check` and `cargo clippy` don't link, so they need neither the source nor a
    // build. A real build with this set fails at link time, loudly.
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
    assert!(
        os == "linux" && arch == "x86_64",
        "this slice builds the Linux x86-64 target only (#32); got {os}/{arch}"
    );

    let openmp = openmp_enabled();
    let libomp = if openmp {
        Some(build_libomp(&pin_value(&pin_text("libomp.pin"), "version")))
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
        .define("GGML_OPENMP", if openmp { "ON" } else { "OFF" })
        .define("GGML_METAL", "OFF")
        .define("GGML_BLAS", "OFF")
        .define("GGML_ACCELERATE", "OFF")
        .define("CMAKE_POSITION_INDEPENDENT_CODE", "ON");

    // The x86-64 ISA baseline is this explicit list, not -march=x86-64-v3, which would also
    // allow BMI1, LZCNT and MOVBE and could move the goldens (ADR 0005).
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

    let dst = cfg.build();
    for d in ["lib", "lib64"] {
        let p = dst.join(d);
        if p.exists() {
            println!("cargo:rustc-link-search=native={}", p.display());
        }
    }

    let mut shim = cc::Build::new();
    if openmp {
        shim.define("WSP_OPENMP", "1").flag("-fopenmp");
    }
    shim.cpp(true)
        .std("c++17")
        .file("shim/shim.cpp")
        .include(src.join("include"))
        .include(src.join("ggml/include"))
        .opt_level(2)
        .compile("wsp_shim");

    // One archive: whisper.cpp, ggml and (with OpenMP) libomp's objects, so nothing about the
    // runtime is left to the link line and its order.
    let parts: Vec<PathBuf> = ["whisper", "ggml", "ggml-cpu", "ggml-base"]
        .iter()
        .map(|l| find_lib(&dst, l))
        .collect();
    let omp = libomp.as_ref().map(|dir| find_lib(dir, "omp"));
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    merge_archives(&parts, omp.as_deref(), &out.join("libwsp_engine.a"));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=wsp_engine");
    let mut system = vec!["stdc++", "m", "pthread"];
    if openmp {
        // libomp loads optional tools and reads the affinity through these; both are in glibc.
        system.push("dl");
    }
    for l in system {
        println!("cargo:rustc-link-lib=dylib={l}");
    }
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
fn build_libomp(version: &str) -> PathBuf {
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
    cfg.build()
}

fn find_lib(prefix: &Path, name: &str) -> PathBuf {
    ["lib", "lib64"]
        .iter()
        .map(|d| prefix.join(d).join(format!("lib{name}.a")))
        .find(|p| p.exists())
        .unwrap_or_else(|| panic!("lib{name}.a not found under {}", prefix.display()))
}

/// Members of a static archive, by name.
fn members(archive: &Path) -> Vec<String> {
    let o = Command::new("ar")
        .arg("t")
        .arg(archive)
        .output()
        .expect("ar t");
    assert!(o.status.success(), "ar t {}", archive.display());
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(String::from)
        .collect()
}

/// Merge static archives into one with an `ar` MRI script. `foreign` is merged in last and
/// none of its member names may already be in the archive: a same-named member would be
/// legal, but a merge is not meant to shadow anything (whisper.cpp's own archives repeat
/// some names, e.g. `quants.c.o` for two architectures, which is not our concern).
fn merge_archives(parts: &[PathBuf], foreign: Option<&Path>, to: &Path) {
    use std::io::Write;
    let _ = fs::remove_file(to);
    let mut script = format!("create {}\n", to.display());
    for p in parts.iter().map(PathBuf::as_path).chain(foreign) {
        script.push_str(&format!("addlib {}\n", p.display()));
    }
    script.push_str("save\nend\n");
    let mut ar = Command::new("ar")
        .arg("-M")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("ar");
    ar.stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    assert!(ar.wait().unwrap().success(), "ar could not merge {parts:?}");
    if let Some(f) = foreign {
        let ours: std::collections::HashSet<String> =
            parts.iter().flat_map(|p| members(p)).collect();
        for n in members(f) {
            assert!(
                !ours.contains(&n),
                "libomp's member {n} shadows one of whisper.cpp's"
            );
        }
    }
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
