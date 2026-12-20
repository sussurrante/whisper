//! OpenMP in the Native core (ADR 0004, #37): LLVM's libomp is linked statically into the
//! CLI and the cdylib, nothing of it is exported, and the core's own blocktime applies.
//! Model-free: it looks at the built artefacts and at the CLI's `info`.
#[path = "../../whisper-core/tests/support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::*;

fn artefacts() -> Vec<(&'static str, PathBuf)> {
    vec![
        (
            "cli",
            build_artifact("sussurrante-whisper-cli", "sussurrante-whisper", false),
        ),
        (
            "cdylib",
            build_artifact("sussurrante-whisper-cdylib", "sussurrante_whisper", true),
        ),
    ]
}

fn tool(name: &str, args: &[&str], file: &Path) -> String {
    let o = Command::new(name).args(args).arg(file).output().unwrap();
    assert!(
        o.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

fn is_openmp_symbol(name: &str) -> bool {
    let n = name.split('@').next().unwrap();
    n.starts_with("omp_")
        || n.starts_with("kmp_")
        || n.starts_with("__kmp")
        || n.starts_with("__kmpc")
        || n.starts_with("GOMP_")
        || n.starts_with("_KMP")
        || n.starts_with("ompt_")
}

#[test]
fn no_openmp_symbol_is_exported_or_imported() {
    for (what, path) in artefacts() {
        // -D: the dynamic symbol table, defined and undefined: what a host could bind to.
        let nm = tool("nm", &["-D"], &path);
        let bad: Vec<&str> = nm
            .lines()
            .filter_map(|l| l.split_whitespace().last())
            .filter(|s| is_openmp_symbol(s))
            .collect();
        assert!(bad.is_empty(), "{what} exposes OpenMP symbols: {bad:?}");
    }
}

#[test]
fn the_runtime_is_inside_no_openmp_or_atomic_library_is_needed() {
    for (what, path) in artefacts() {
        let needed: Vec<String> = tool("readelf", &["-d"], &path)
            .lines()
            .filter(|l| l.contains("(NEEDED)"))
            .map(String::from)
            .collect();
        for lib in ["libgomp", "libomp", "libiomp", "libatomic"] {
            assert!(
                !needed.iter().any(|l| l.contains(lib)),
                "{what} needs {lib}: {needed:?}"
            );
        }
    }
}

fn info_with(env: &[(&str, &str)]) -> Output {
    let (_, cli) = &artefacts()[0];
    Command::new(cli)
        .arg("info")
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

#[test]
fn the_build_has_openmp_on_and_it_is_llvms_runtime() {
    let o = info_with(&[]);
    assert!(o.status.success());
    let info: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let kernels = info["kernel_path"].as_str().unwrap();
    assert!(kernels.contains("OPENMP = 1"), "{kernels}");
    // Only LLVM's runtime has KMP_SETTINGS: its dump proves which runtime is in the binary.
    let o = info_with(&[("KMP_SETTINGS", "1")]);
    let log = String::from_utf8_lossy(&o.stderr);
    assert!(log.contains("KMP_BLOCKTIME"), "{log}");
}

/// The blocktime in the last settings dump libomp printed, i.e. the one it runs with.
fn effective_blocktime(env: &[(&str, &str)]) -> String {
    let mut env = env.to_vec();
    env.push(("KMP_SETTINGS", "1"));
    let o = info_with(&env);
    let log = String::from_utf8_lossy(&o.stderr).into_owned();
    log.lines()
        .filter_map(|l| l.trim().strip_prefix("KMP_BLOCKTIME="))
        .next_back()
        .unwrap_or_else(|| panic!("no KMP_BLOCKTIME in the settings dump:\n{log}"))
        .to_string()
}

#[test]
fn the_core_leaves_libomps_default_blocktime() {
    // ADR 0004: blocktime 0 cost 4.9 to 5.3 % on the CI runner, over the 5 % limit, so the
    // default came back. Setting it again is `BLOCKTIME_MS` in `whisper-core/src/engine.rs`.
    // libomp 20's own default: 200 ms, but 0 on a hybrid (P/E core) CPU (`KMP_DEFAULT_BLOCKTIME`).
    let hybrid = Path::new("/sys/devices/cpu_atom").exists();
    assert_eq!(
        effective_blocktime(&[]),
        if hybrid { "0ms" } else { "200ms" }
    );
}

#[test]
fn a_host_kmp_blocktime_reaches_the_cores_embedded_runtime() {
    // The runtime is ours and statically inside the library, but it reads the process
    // environment like any libomp: an operator who oversubscribes cores on purpose can set
    // it (ADR 0004). Nothing in the core overrides it.
    assert_eq!(effective_blocktime(&[("KMP_BLOCKTIME", "0")]), "0ms");
    assert_eq!(effective_blocktime(&[("KMP_BLOCKTIME", "77")]), "77ms");
}
