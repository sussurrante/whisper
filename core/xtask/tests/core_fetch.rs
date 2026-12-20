//! `cargo xtask core fetch --check`: what the build needs outside the repo (the engine
//! source at the pinned commit, the `base` model, the fixture), verified without a network.
//! The downloading half runs for real in CI's cold-cache path.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn check(cache: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["core", "fetch", "--check"])
        .env("SUSSURRANTE_WHISPER_CACHE_DIR", cache)
        .output()
        .expect("run xtask")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-fetch-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn an_empty_cache_is_missing_everything() {
    let cache = temp("empty");
    let o = check(&cache);
    assert!(!o.status.success());
    let e = stderr(&o);
    for what in [
        "engine",
        "model base",
        "model silero-v6.2.0",
        "fixture jfk.wav",
    ] {
        assert!(e.contains(what), "{what} not reported:\n{e}");
    }
}

#[test]
fn a_model_with_the_wrong_checksum_is_rejected() {
    let cache = temp("badmodel");
    fs::create_dir_all(cache.join("models")).unwrap();
    fs::write(cache.join("models/ggml-base.bin"), b"not the model").unwrap();
    let e = stderr(&check(&cache));
    assert!(e.contains("model base") && e.contains("sha256"), "{e}");
}

#[test]
fn an_engine_directory_at_another_commit_is_rejected() {
    let cache = temp("badengine");
    let pin =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../whisper-sys/engine.pin"))
            .unwrap();
    let commit = pin
        .lines()
        .find_map(|l| l.strip_prefix("commit = "))
        .unwrap()
        .trim();
    let dir = cache.join("engine").join(commit);
    fs::create_dir_all(dir.join("include")).unwrap();
    fs::write(dir.join("include/whisper.h"), "").unwrap();
    for args in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    let e = stderr(&check(&cache));
    assert!(
        e.contains("engine") && e.contains("not the pinned commit"),
        "{e}"
    );
}
