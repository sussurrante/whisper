use std::{env, path::PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = env::var("WSP_WHISPER_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest.join("../../whisper.cpp"));
    let src = src.canonicalize().expect("whisper.cpp source not found (set WSP_WHISPER_DIR)");
    println!("cargo:rerun-if-env-changed=WSP_WHISPER_DIR");
    println!("cargo:rerun-if-changed=shim/shim.c");

    // The pin is the source commit, not the version string: v1.9.6 reports "1.9.6-dev"
    // unless WHISPER_BUILD_IS_DEV=OFF, and the string never identifies a commit.
    const PINNED_COMMIT: &str = "96ec4d9823e9d0211944172da35f9f29134af990";
    let head = std::process::Command::new("git")
        .args(["-C", src.to_str().unwrap(), "rev-parse", "HEAD"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    assert_eq!(head, PINNED_COMMIT, "whisper.cpp source is not the pinned v1.9.6 commit");

    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();

    // Spike: WSP_OPENMP=off | libomp (static LLVM libomp.a from WSP_LIBOMP_DIR) | gomp (system libgomp.so, dynamic)
    //        | gomp-static (system libgomp.a; fails for the cdylib, see README)
    println!("cargo:rerun-if-env-changed=WSP_OPENMP");
    println!("cargo:rerun-if-env-changed=WSP_LIBOMP_DIR");
    let omp = env::var("WSP_OPENMP").unwrap_or_else(|_| "off".into());
    let mut cfg = cmake::Config::new(&src);
    // Always Release: the cmake crate would otherwise follow the Rust profile (Debug in dev builds).
    cfg.profile("Release")
        .define("BUILD_SHARED_LIBS", "OFF")
        .define("WHISPER_BUILD_IS_DEV", "OFF")
        .define("WHISPER_BUILD_EXAMPLES", "OFF")
        .define("WHISPER_BUILD_TESTS", "OFF")
        .define("WHISPER_BUILD_SERVER", "OFF")
        .define("WHISPER_SDL2", "OFF")
        .define("GGML_NATIVE", "OFF")
        .define("GGML_BACKEND_DL", "OFF")
        .define("GGML_OPENMP", if omp == "off" { "OFF" } else { "ON" })
        .define("GGML_METAL", "OFF")
        .define("GGML_BLAS", "OFF")
        .define("GGML_ACCELERATE", "OFF")
        .define("CMAKE_POSITION_INDEPENDENT_CODE", "ON");

    // One ISA baseline per target (ADR 0002): no runtime CPU-variant dispatch.
    match arch.as_str() {
        "x86_64" => {
            // x86-64-v3 class: AVX, AVX2, FMA, F16C, BMI2. No AVX-512, no AVX-VNNI.
            for f in ["GGML_AVX", "GGML_AVX2", "GGML_FMA", "GGML_F16C", "GGML_BMI2"] {
                cfg.define(f, "ON");
            }
            for f in ["GGML_AVX_VNNI", "GGML_AVX512", "GGML_AVX512_VBMI", "GGML_AVX512_VNNI", "GGML_AVX512_BF16", "GGML_AMX_TILE", "GGML_AMX_INT8", "GGML_AMX_BF16", "GGML_SSE42"] {
                cfg.define(f, if f == "GGML_SSE42" { "ON" } else { "OFF" });
            }
        }
        "aarch64" => {
            let a = env::var("WSP_ARM_ARCH").unwrap_or_else(|_| "armv8.2-a+dotprod+fp16".into());
            cfg.define("GGML_CPU_ARM_ARCH", &a);
        }
        _ => {}
    }
    println!("cargo:rerun-if-env-changed=WSP_ARM_ARCH");

    let dst = cfg.build();
    let lib = dst.join("lib");
    println!("cargo:rustc-link-search=native={}", lib.display());
    if dst.join("lib64").exists() {
        println!("cargo:rustc-link-search=native={}", dst.join("lib64").display());
    }

    cc::Build::new()
        .file("shim/shim.c")
        .include(src.join("include"))
        .include(src.join("ggml/include"))
        .opt_level(2)
        .compile("wsp_shim");

    for l in ["whisper", "ggml", "ggml-cpu", "ggml-base"] {
        println!("cargo:rustc-link-lib=static={l}");
    }
    match omp.as_str() {
        "off" => {}
        "libomp" => {
            let d = env::var("WSP_LIBOMP_DIR").expect("WSP_LIBOMP_DIR");
            println!("cargo:rustc-link-search=native={d}");
            println!("cargo:rustc-link-lib=static=omp");
            println!("cargo:rustc-link-lib=dylib=dl");
            println!("cargo:rustc-link-lib=dylib=atomic");
        }
        "gomp" => println!("cargo:rustc-link-lib=dylib=gomp"),
        "gomp-static" => { println!("cargo:rustc-link-search=native=/usr/lib/gcc/x86_64-linux-gnu/13"); println!("cargo:rustc-link-lib=static=gomp"); }
        o => panic!("WSP_OPENMP={o}"),
    }
    match os.as_str() {
        "macos" => println!("cargo:rustc-link-lib=dylib=c++"),
        _ => {
            // Spike: WSP_STATIC_CXX=1 links libstdc++.a (needs a PIC libstdc++.a, e.g. the manylinux gcc-toolset one)
            println!("cargo:rerun-if-env-changed=WSP_STATIC_CXX");
            if env::var("WSP_STATIC_CXX").is_ok() {
                let out = std::process::Command::new("g++").arg("-print-file-name=libstdc++.a").output().unwrap();
                let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
                println!("cargo:rustc-link-search=native={}", p.parent().unwrap().display());
                println!("cargo:rustc-link-lib=static=stdc++");
            } else { println!("cargo:rustc-link-lib=dylib=stdc++"); }
            println!("cargo:rustc-link-lib=dylib=m");
            println!("cargo:rustc-link-lib=dylib=pthread");
        }
    }
}
