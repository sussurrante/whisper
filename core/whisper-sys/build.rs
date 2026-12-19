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
    println!("cargo:rerun-if-changed=shim/shim.cpp");
    for v in [
        "SUSSURRANTE_WHISPER_CACHE_DIR",
        "SUSSURRANTE_WHISPER_ENGINE_DIR",
        "SUSSURRANTE_WHISPER_CHECK_ONLY",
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
        // Off for this slice; ticket B09 turns OpenMP on (ADR 0004).
        .define("GGML_OPENMP", "OFF")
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

    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("shim/shim.cpp")
        .include(src.join("include"))
        .include(src.join("ggml/include"))
        .opt_level(2)
        .compile("wsp_shim");

    for l in ["whisper", "ggml", "ggml-cpu", "ggml-base"] {
        println!("cargo:rustc-link-lib=static={l}");
    }
    for l in ["stdc++", "m", "pthread"] {
        println!("cargo:rustc-link-lib=dylib={l}");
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
