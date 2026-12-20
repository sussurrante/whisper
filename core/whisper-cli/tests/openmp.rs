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

/// What a host could bind to: the symbols a binary exports or imports. Linux: the dynamic symbol
/// table (`nm -D`, defined and undefined). macOS: the export trie (`dyld_info -exports`; an
/// executable's own symbol table also lists its hidden globals) and the undefined symbols.
fn exposed_symbols(path: &Path) -> Vec<String> {
    let lines = |s: String| -> Vec<String> {
        s.lines()
            .filter_map(|l| l.split_whitespace().last())
            .map(String::from)
            .collect()
    };
    if cfg!(target_os = "macos") {
        let mut v = lines(tool("dyld_info", &["-exports"], path));
        v.extend(lines(tool("nm", &["-u"], path)));
        v
    } else {
        lines(tool("nm", &["-D"], path))
    }
}

#[test]
fn no_openmp_symbol_is_exported_or_imported() {
    for (what, path) in artefacts() {
        let bad: Vec<String> = exposed_symbols(&path)
            .into_iter()
            .filter(|s| is_openmp_symbol(s.trim_start_matches('_')))
            .collect();
        assert!(bad.is_empty(), "{what} exposes OpenMP symbols: {bad:?}");
    }
}

/// The shared libraries a binary needs: `readelf -d` NEEDED entries, or `otool -L` on macOS.
fn needed(path: &Path) -> Vec<String> {
    if cfg!(target_os = "macos") {
        tool("otool", &["-L"], path)
            .lines()
            .skip(1)
            .map(|l| l.trim().to_string())
            .collect()
    } else {
        tool("readelf", &["-d"], path)
            .lines()
            .filter(|l| l.contains("(NEEDED)"))
            .map(String::from)
            .collect()
    }
}

#[test]
fn the_runtime_is_inside_no_openmp_or_atomic_library_is_needed() {
    for (what, path) in artefacts() {
        let needed = needed(&path);
        for lib in ["libgomp", "libomp", "libiomp", "libatomic"] {
            assert!(
                !needed.iter().any(|l| l.contains(lib)),
                "{what} needs {lib}: {needed:?}"
            );
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn libstdcxx_is_linked_statically() {
    // ADR 0005: no GLIBCXX requirement; only the libc family and libgcc_s remain.
    for (what, path) in artefacts() {
        let needed = needed(&path);
        assert!(
            !needed.iter().any(|l| l.contains("libstdc++")),
            "{what} needs libstdc++: {needed:?}"
        );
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
    // ADR 0004: blocktime 0 cost 2.2 to 5.3 % on the CI runner (three of four runs at 4.9 % or
    // more), on the 5 % limit, so the default came back. Setting it again is `BLOCKTIME_MS` in `whisper-core/src/engine.rs`.
    // libomp 20's own default: 200 ms, but 0 on a hybrid (P/E core) CPU (`KMP_DEFAULT_BLOCKTIME`).
    // On macOS arm64 (a macos-15 runner, #38) it is 0 as well: observed, not derived, and the 5 %
    // single-process cost of ADR 0004 was measured on Linux x86-64 only.
    let hybrid = Path::new("/sys/devices/cpu_atom").exists();
    let zero_by_default = hybrid || cfg!(target_os = "macos");
    assert_eq!(
        effective_blocktime(&[]),
        if zero_by_default { "0ms" } else { "200ms" }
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

/// The same CLI built with `SUSSURRANTE_WHISPER_OPENMP=off`: ggml's own thread pool, no libomp.
/// Its own target directory, so the two builds don't evict each other.
fn cli_without_openmp() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/openmp-off");
    build_artifact_with(
        "sussurrante-whisper-cli",
        "sussurrante-whisper",
        false,
        &[
            ("SUSSURRANTE_WHISPER_OPENMP", "off"),
            ("CARGO_TARGET_DIR", dir.to_str().unwrap()),
        ],
    )
}

#[derive(serde::Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    result: Option<&'a serde_json::value::RawValue>,
    diag: Option<serde_json::Value>,
}

/// The Transcript's bytes, exactly as the CLI wrote them.
fn transcript(cli: &Path, model: &Path, audio: &Path, threads: u32) -> String {
    transcript_with(cli, model, audio, threads, &[]).0
}

/// The Transcript and `diag.threads`, with extra environment for the CLI process.
fn transcript_with(
    cli: &Path,
    model: &Path,
    audio: &Path,
    threads: u32,
    env: &[(&str, &str)],
) -> (String, u64) {
    let o = Command::new(cli)
        .envs(env.iter().copied())
        .args(["transcribe", "--model"])
        .arg(model)
        .args(["--options", &format!(r#"{{"threads":{threads}}}"#)])
        .arg(audio)
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    let envelope: Envelope = serde_json::from_str(&out).unwrap();
    let result = envelope
        .result
        .unwrap_or_else(|| panic!("{} failed on {}: {out}", cli.display(), audio.display()))
        .get()
        .to_string();
    let diag_threads = envelope.diag.as_ref().unwrap()["threads"].as_u64().unwrap();
    (result, diag_threads)
}

#[test]
#[ignore = "needs the base model and the fixtures: cargo xtask core fetch"]
fn openmp_on_gives_byte_identical_transcripts_to_openmp_off() {
    let off = cli_without_openmp();
    let on = artefacts().remove(0).1;
    let kernels = |cli: &Path| {
        String::from_utf8(Command::new(cli).arg("info").output().unwrap().stdout).unwrap()
    };
    // Not vacuous: the two binaries really differ in the runtime.
    assert!(kernels(&on).contains("OPENMP = 1"));
    assert!(
        !kernels(&off).contains("OPENMP = 1"),
        "the off build has OpenMP"
    );

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/conformance/fixtures");
    let audio = [
        jfk_wav(),
        fixtures.join("tone_44k_stereo.wav"),
        fixtures.join("silence_5s.wav"),
        fixtures.join("tone_44k_stereo.mp3"),
    ];
    for model in [base_model(), tiny_model()] {
        for a in &audio {
            for threads in [1, 2, 4, 8] {
                assert_eq!(
                    transcript(&on, &model, a, threads),
                    transcript(&off, &model, a, threads),
                    "{} on {} at {threads} threads differs between OpenMP on and off",
                    a.display(),
                    model.display()
                );
            }
        }
    }
}

/// Host environment variables that cap or reshape an OpenMP team.
const TEAM_ALTERING_ENV: &[(&str, &str)] = &[
    ("OMP_THREAD_LIMIT", "1"),
    ("KMP_ALL_THREADS", "1"),
    ("KMP_DEVICE_THREAD_LIMIT", "1"),
    ("OMP_DYNAMIC", "true"),
    ("KMP_DYNAMIC_MODE", "thread_limit"),
    ("OMP_MAX_ACTIVE_LEVELS", "0"),
    ("OMP_NUM_THREADS", "1"),
    ("OMP_NESTED", "false"),
];

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn a_hosts_openmp_environment_never_makes_diagnostics_misreport_the_threads() {
    // The environment may cap the team (the engine can't be made to ignore it), but then
    // the Diagnostics say how many threads ran, and the Transcript is exactly the one an
    // explicit run with that many threads gives.
    let (cli, model, wav) = (artefacts().remove(0).1, base_model(), jfk_wav());
    let (clean, threads) = transcript_with(&cli, &model, &wav, 4, &[]);
    assert_eq!(threads, 4);
    for env in TEAM_ALTERING_ENV {
        let (got, reported) = transcript_with(&cli, &model, &wav, 4, &[*env]);
        if env.0 == "OMP_DYNAMIC" {
            // ADR 0004: with dynamic adjustment the runtime may grant a different team later
            // than the one the probe saw (it adapts to the machine's load), so the probe is a
            // sample, not a guarantee, and no Transcript can be tied to it. Linux x86-64 happened
            // to be stable; Linux arm64 on a busy runner is not (#38). Bounds only.
            assert!(
                (1..=4).contains(&reported),
                "{}={}: {reported}",
                env.0,
                env.1
            );
            continue;
        }
        let (reference, _) = transcript_with(&cli, &model, &wav, reported as u32, &[]);
        assert_eq!(
            got, reference,
            "{}={}: Diagnostics say {reported} threads, but the Transcript is not that run's",
            env.0, env.1
        );
        if matches!(env.0, "OMP_THREAD_LIMIT" | "KMP_ALL_THREADS") {
            assert_eq!(reported, 1, "{}={}", env.0, env.1);
            assert_ne!(
                got, clean,
                "the cap should have changed this fixture's output"
            );
        }
    }
}
