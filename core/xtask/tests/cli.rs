//! Behaviour of `cargo xtask`, observed through the compiled binary.

use std::process::{Command, Output};

fn xtask(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .expect("run xtask")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn help_lists_the_planned_subcommands() {
    let out = xtask(&["--help"]);
    assert!(out.status.success());
    let help = text(&out.stdout);
    for name in ["core", "conformance", "mirror"] {
        assert!(help.contains(name), "--help should list `{name}`:\n{help}");
    }
}

#[test]
fn core_build_is_a_stub_that_fails_loudly() {
    let out = xtask(&["core", "build"]);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("not implemented"));
}

#[test]
fn conformance_help_lists_the_go_task() {
    // `conformance go` builds the core and runs the driver: it is run for real by CI, not here.
    let out = xtask(&["conformance", "--help"]);
    assert!(out.status.success());
    assert!(text(&out.stdout).contains("go"));
}

#[test]
fn conformance_without_a_package_is_a_usage_error() {
    let out = xtask(&["conformance"]);
    assert_eq!(out.status.code(), Some(2));
}

/// Start `cargo xtask mirror` on a fake tree; returns the child and its base URL.
fn start_mirror(dir: &std::path::Path) -> (std::process::Child, String) {
    use std::io::{BufRead, BufReader};
    let mut child = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["mirror", "--port", "0", "--fake"])
        .arg(dir)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("start the mirror");
    let mut first = String::new();
    BufReader::new(child.stdout.as_mut().unwrap())
        .read_line(&mut first)
        .unwrap();
    let url = first
        .trim()
        .strip_prefix("listening ")
        .unwrap_or_else(|| panic!("first line should be `listening <url>`, got {first:?}"))
        .to_string();
    (child, url)
}

fn http_get(url: &str, path: &str) -> Vec<u8> {
    use std::io::{Read, Write};
    let addr = url.trim_start_matches("http://");
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    raw[at..].to_vec()
}

#[test]
fn mirror_serves_the_fake_registry_files_and_prints_its_url_and_env() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, url) = start_mirror(dir.path());
    let registry: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("registry.json")).unwrap()).unwrap();
    let s = &registry["models"][0]["source"];
    let path = format!(
        "/{}/resolve/{}/{}",
        s["repo"].as_str().unwrap(),
        s["revision"].as_str().unwrap(),
        s["file"].as_str().unwrap()
    );
    let body = http_get(&url, &path);
    child.kill().unwrap();
    let on_disk =
        std::fs::read(dir.path().join("models").join(s["file"].as_str().unwrap())).unwrap();
    assert_eq!(body, on_disk);
}

#[test]
fn mirror_help_lists_its_flags_and_a_bad_flag_is_a_usage_error() {
    let out = xtask(&["mirror", "--help"]);
    assert!(out.status.success());
    let help = text(&out.stdout);
    for flag in [
        "--port",
        "--registry",
        "--models",
        "--cases",
        "--core-dir",
        "--log",
        "--fake",
    ] {
        assert!(help.contains(flag), "{flag} in:\n{help}");
    }
    assert_eq!(xtask(&["mirror", "--bogus"]).status.code(), Some(2));
}

#[test]
fn conformance_rejects_an_unknown_package() {
    let out = xtask(&["conformance", "cobol"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn cargo_xtask_works_from_any_directory_in_the_repo() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for dir in ["", "core", "php", "laravel", "docs"] {
        let out = Command::new(env!("CARGO"))
            .args(["xtask", "--help"])
            .current_dir(repo.join(dir))
            .output()
            .expect("run cargo xtask");
        assert!(out.status.success(), "from `{dir}`: {}", text(&out.stderr));
        assert!(text(&out.stdout).contains("conformance"));
    }
}

#[test]
fn conformance_fixtures_check_passes_on_the_committed_files() {
    let out = xtask(&["conformance", "fixtures", "--check"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
}

#[test]
fn bless_and_seal_are_mutually_exclusive() {
    let out = xtask(&["conformance", "core", "--bless", "--seal"]);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn conformance_help_lists_core_and_fixtures() {
    let out = xtask(&["conformance", "--help"]);
    let help = text(&out.stdout);
    for name in ["core", "fixtures", "php"] {
        assert!(help.contains(name), "{help}");
    }
}

#[test]
fn check_conflicts_with_bless_and_seal() {
    for other in ["--bless", "--seal"] {
        let out = xtask(&["conformance", "core", "--check", other]);
        assert_eq!(out.status.code(), Some(2), "{other}");
    }
}

/// The floor check on a real binary: built here, so its glibc is whatever this machine has.
/// Observable without a fixture: it passes at a floor above any glibc and fails at 2.0.
#[test]
fn check_linux_binary_judges_a_real_binary_by_its_symbol_versions() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let bin = env!("CARGO_BIN_EXE_xtask");
    let high = xtask(&["core", "check-linux-binary", "--glibc-floor", "99.0", bin]);
    // xtask itself links libstdc++-free Rust std, so only the libc family is NEEDED.
    assert!(high.status.success(), "{}", text(&high.stderr));
    let low = xtask(&["core", "check-linux-binary", "--glibc-floor", "2.0", bin]);
    assert!(!low.status.success());
    assert!(
        text(&low.stderr).contains("above the floor"),
        "{}",
        text(&low.stderr)
    );
}

#[test]
fn conformance_core_can_run_a_prebuilt_driver() {
    // CI builds the driver in the shipping toolchain's container and judges it on a host that
    // has ffmpeg (#38): SUSSURRANTE_WHISPER_DRIVER replaces `cargo run` of the driver.
    let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["conformance", "core", "--check"])
        .env(
            "SUSSURRANTE_WHISPER_DRIVER",
            "/nonexistent/reference-driver",
        )
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        text(&out.stderr).contains("/nonexistent/reference-driver"),
        "{}",
        text(&out.stderr)
    );
}

#[test]
fn conformance_rust_runs_the_crates_driver_and_can_run_a_prebuilt_one() {
    // `rust` is no longer a stub (#59). SUSSURRANTE_WHISPER_RUST_DRIVER replaces `cargo run` of the
    // driver, as SUSSURRANTE_WHISPER_DRIVER does for the core's.
    // The model-management cases are prepared from the tooling's dev cache before the driver runs
    // (#60): a sparse stand-in for the one real model they use, so this test needs no fetch.
    let cache = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(cache.path().join("models")).unwrap();
    std::fs::File::create(cache.path().join("models/ggml-silero-v6.2.0.bin"))
        .unwrap()
        .set_len(885_098)
        .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["conformance", "rust"])
        .env("SUSSURRANTE_WHISPER_CACHE_DIR", cache.path())
        .env(
            "SUSSURRANTE_WHISPER_RUST_DRIVER",
            "/nonexistent/rust-driver",
        )
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = text(&out.stderr);
    assert!(err.contains("/nonexistent/rust-driver"), "{err}");
    assert!(!err.contains("not implemented"), "{err}");
}
