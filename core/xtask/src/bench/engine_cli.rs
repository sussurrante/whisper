//! The only comparison the benchmark makes (#22 Q9): `whisper-cli` built from the same engine
//! commit as the core, with the same ISA baseline and the same OpenMP runtime (the pinned LLVM
//! libomp the core links, found in the core's own build output). Built out of tree into the dev
//! cache, never into the engine tree and never committed.
#[path = "../../../whisper-sys/src/isa.rs"]
#[allow(dead_code)]
mod isa;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The x86-64 ISA baseline, as `build.rs` states it (ADR 0005): a test keeps the two in step.
const X86_ON: [&str; 6] = [
    "GGML_SSE42",
    "GGML_AVX",
    "GGML_AVX2",
    "GGML_FMA",
    "GGML_F16C",
    "GGML_BMI2",
];
const X86_OFF: [&str; 8] = [
    "GGML_AVX_VNNI",
    "GGML_AVX512",
    "GGML_AVX512_VBMI",
    "GGML_AVX512_VNNI",
    "GGML_AVX512_BF16",
    "GGML_AMX_TILE",
    "GGML_AMX_INT8",
    "GGML_AMX_BF16",
];

/// The cmake `-D` options of the baseline build: `build.rs`'s, with the examples on.
pub fn cmake_options(os: &str, arch: &str, libomp_dir: &Path) -> Result<Vec<String>, String> {
    let target = isa::target_for(os, arch).ok_or(format!("no v1 target for {os} {arch}"))?;
    let macos = os == "macos";
    let mut o: Vec<String> = [
        "CMAKE_BUILD_TYPE=Release",
        "BUILD_SHARED_LIBS=OFF",
        "WHISPER_BUILD_IS_DEV=OFF",
        "WHISPER_BUILD_EXAMPLES=ON",
        "WHISPER_BUILD_TESTS=OFF",
        "WHISPER_BUILD_SERVER=OFF",
        "WHISPER_SDL2=OFF",
        "WHISPER_CURL=OFF",
        "GGML_NATIVE=OFF",
        "GGML_BACKEND_DL=OFF",
        "GGML_CPU_ALL_VARIANTS=OFF",
        "GGML_METAL=OFF",
        "GGML_BLAS=OFF",
        "GGML_ACCELERATE=OFF",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let libomp_a = libomp_dir.join("lib/libomp.a");
    if macos {
        // Apple clang has no -fopenmp: the flags are passed by hand, as build.rs does.
        o.push("GGML_OPENMP=OFF".into());
        o.push("CMAKE_OSX_DEPLOYMENT_TARGET=11.0".into());
        o.push("CMAKE_OSX_ARCHITECTURES=arm64".into());
        let flags = format!(
            "-fno-common -Xpreprocessor -fopenmp -I{} -DGGML_USE_OPENMP",
            libomp_dir.join("include").display()
        );
        o.push(format!("CMAKE_C_FLAGS={flags}"));
        o.push(format!("CMAKE_CXX_FLAGS={flags}"));
        o.push(format!("CMAKE_EXE_LINKER_FLAGS={}", libomp_a.display()));
    } else {
        // ggml is compiled with the host compiler's OpenMP and linked with the pinned libomp.
        o.push("GGML_OPENMP=ON".into());
        for l in ["C", "CXX"] {
            o.push(format!("OpenMP_{l}_FLAGS=-fopenmp"));
            o.push(format!("OpenMP_{l}_LIB_NAMES=omp"));
        }
        o.push(format!("OpenMP_omp_LIBRARY={}", libomp_a.display()));
    }
    match target.compiler_arch {
        Some(march) => o.push(format!("GGML_CPU_ARM_ARCH={march}")),
        None => {
            o.extend(X86_ON.iter().map(|f| format!("{f}=ON")));
            o.extend(X86_OFF.iter().map(|f| format!("{f}=OFF")));
        }
    }
    Ok(o)
}

/// The newest `libomp-build` directory of the core's own release build of `whisper-sys`. Newest
/// is the choice, documented rather than asserted: `cargo xtask bench` has just run `cargo build
/// --release`, and every `whisper-sys` build verifies its libomp tarballs against `libomp.pin`,
/// so all candidates are the same pinned libomp 20.1.8; the one the cdylib linked is the newest. Cargo
/// puts build output at `build/<package>-<hash>/out` or `build/<package>/<hash>/out`, by version.
pub fn find_libomp(root: &Path) -> Result<PathBuf, String> {
    let build = root.join("target/release/build");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let mut dirs = vec![(build.clone(), 0)];
    while let Some((dir, depth)) = dirs.pop() {
        for e in fs::read_dir(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .flatten()
        {
            let p = e.path();
            if p.ends_with("libomp-build") {
                if let Ok(m) = fs::metadata(p.join("lib/libomp.a")).and_then(|m| m.modified()) {
                    if best.as_ref().is_none_or(|(t, _)| m > *t) {
                        best = Some((m, p));
                    }
                }
            } else if depth < 3
                && p.is_dir()
                && (depth > 0
                    || e.file_name()
                        .to_string_lossy()
                        .starts_with("sussurrante-whisper-sys"))
            {
                dirs.push((p, depth + 1));
            }
        }
    }
    best.map(|(_, d)| d).ok_or_else(|| {
        format!(
            "no libomp.a under {}: build the core in release first",
            build.display()
        )
    })
}

fn run(c: &mut Command, what: &str) -> Result<(), String> {
    let s = c.status().map_err(|e| format!("{what}: {e}"))?;
    s.success().then_some(()).ok_or(format!("{what} failed"))
}

/// Builds (or reuses) the engine's `whisper-cli` for this commit and target; returns the binary.
pub fn ensure(root: &Path, cache: &Path, commit: &str) -> Result<PathBuf, String> {
    let target = isa::target_for(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or("this platform has no v1 target")?;
    let src = cache.join("engine").join(commit);
    if !src.join("CMakeLists.txt").is_file() {
        return Err(format!(
            "{} has no engine source: cargo xtask core fetch",
            src.display()
        ));
    }
    let libomp = find_libomp(root)?;
    let opts = cmake_options(std::env::consts::OS, std::env::consts::ARCH, &libomp)?;
    let build = cache
        .join("bench")
        .join(format!("engine-cli-{commit}-{}", target.id));
    let stamp = build.join("bench-options.txt");
    let bin = build.join("bin/whisper-cli");
    let wanted = opts.join("\n");
    if bin.is_file() && fs::read_to_string(&stamp).is_ok_and(|s| s == wanted) {
        return Ok(bin);
    }
    fs::create_dir_all(&build).map_err(|e| e.to_string())?;
    let mut configure = Command::new("cmake");
    configure.arg("-S").arg(&src).arg("-B").arg(&build);
    for o in &opts {
        configure.arg(format!("-D{o}"));
    }
    run(&mut configure, "cmake configure of whisper-cli")?;
    run(
        Command::new("cmake")
            .arg("--build")
            .arg(&build)
            .args(["--target", "whisper-cli", "-j"])
            .arg(
                std::thread::available_parallelism()
                    .map_or(4, |n| n.get())
                    .to_string(),
            ),
        "cmake build of whisper-cli",
    )?;
    fs::write(&stamp, wanted).map_err(|e| e.to_string())?;
    bin.is_file()
        .then_some(bin)
        .ok_or("the build produced no bin/whisper-cli".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_baseline_has_the_cores_isa_baseline_and_openmp() {
        let o = cmake_options("linux", "x86_64", Path::new("/omp")).unwrap();
        for want in [
            "GGML_NATIVE=OFF",
            "GGML_AVX2=ON",
            "GGML_BMI2=ON",
            "GGML_AVX512=OFF",
            "GGML_OPENMP=ON",
            "OpenMP_omp_LIBRARY=/omp/lib/libomp.a",
            "WHISPER_BUILD_EXAMPLES=ON",
        ] {
            assert!(o.iter().any(|x| x == want), "{want} in {o:?}");
        }
        let arm = cmake_options("linux", "aarch64", Path::new("/omp")).unwrap();
        assert!(
            arm.iter()
                .any(|x| x == "GGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16"),
            "{arm:?}"
        );
        let mac = cmake_options("macos", "aarch64", Path::new("/omp")).unwrap();
        assert!(
            mac.iter().any(|x| x == "GGML_OPENMP=OFF")
                && mac.iter().any(|x| x.contains("-Xpreprocessor -fopenmp")),
            "{mac:?}"
        );
        assert!(cmake_options("windows", "x86_64", Path::new("/omp")).is_err());
    }

    #[test]
    fn the_x86_lists_are_the_ones_build_rs_uses() {
        // The two lists are copied from whisper-sys/build.rs; if it changes, this fails.
        let build = include_str!("../../../whisper-sys/build.rs");
        for f in X86_ON.iter().chain(X86_OFF.iter()) {
            assert!(
                build.contains(&format!("\"{f}\"")),
                "{f} is not in whisper-sys/build.rs"
            );
        }
        let count = |section: &str| section.matches("\"GGML_").count();
        let on = build
            .split("for on in [")
            .nth(1)
            .unwrap()
            .split(']')
            .next()
            .unwrap();
        let off = build
            .split("for off in [")
            .nth(1)
            .unwrap()
            .split(']')
            .next()
            .unwrap();
        assert_eq!(
            (count(on), count(off)),
            (X86_ON.len(), X86_OFF.len()),
            "build.rs has a feature this list lacks"
        );
    }
}
