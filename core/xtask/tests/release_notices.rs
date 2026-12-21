//! `cargo xtask release notices`: THIRD_PARTY_NOTICES for an archive, and the checks that it
//! says what #40 requires.
mod common;
use common::*;
use std::fs;
use std::path::Path;

const NATIVE: &str = "# Native\n\n## whisper.cpp and ggml (MIT)\n\nCopyright the ggml authors.\n\n## LLVM OpenMP (Apache-2.0 WITH LLVM-exception)\n\nstatically linked libomp.\n\n<!-- linux-only:start -->\n## libstdc++ and libgcc (GCC Runtime Library Exception 3.1)\n\nlinked statically.\n<!-- linux-only:end -->\n";
const RUST: &str = "## Rust dependencies\n\n### Rust standard library (MIT OR Apache-2.0)\n\nstd.\n\n### Mozilla Public License 2.0 (MPL-2.0)\n\nUsed by:\n- symphonia 0.5.4: <https://crates.io/crates/symphonia/0.5.4>\n- symphonia-core 0.5.5: <https://crates.io/crates/symphonia-core/0.5.5>\n\n```\nMPL text\n```\n";
const LOCK: &str = "version = 4\n\n[[package]]\nname = \"symphonia\"\nversion = \"0.5.4\"\n\n[[package]]\nname = \"symphonia-core\"\nversion = \"0.5.5\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n";
const LLVM: &str = "LLVM LICENSE.TXT\n---- LLVM Exceptions to the Apache 2.0 License ----\nAs an exception, if, as a result of your compiling your source code, portions\n";
const ENGINE: &str = "MIT License\n\nCopyright (c) 2023-2026 The ggml authors\n";

struct Kit {
    d: tempfile::TempDir,
}

fn kit(native: &str, rust: &str, lock: &str) -> Kit {
    let d = tempfile::tempdir().unwrap();
    for (n, b) in [
        ("native.md", native),
        ("rust.md", rust),
        ("Cargo.lock", lock),
        ("llvm.txt", LLVM),
        ("engine.txt", ENGINE),
    ] {
        fs::write(d.path().join(n), b).unwrap();
    }
    Kit { d }
}

fn p(k: &Kit, n: &str) -> String {
    k.d.path().join(n).to_str().unwrap().to_string()
}

fn notices(k: &Kit, kind: &str, platform: &str) -> std::process::Output {
    let mut a = vec![
        "release".to_string(),
        "notices".into(),
        "--kind".into(),
        kind.into(),
        "--platform".into(),
        platform.into(),
        "--native".into(),
        p(k, "native.md"),
        "--libomp-license".into(),
        p(k, "llvm.txt"),
        "--engine-license".into(),
        p(k, "engine.txt"),
        "--out".into(),
        p(k, "OUT"),
    ];
    if kind == "shared" {
        a.extend([
            "--rust".into(),
            p(k, "rust.md"),
            "--lock".into(),
            p(k, "Cargo.lock"),
        ]);
    }
    let refs: Vec<&str> = a.iter().map(String::as_str).collect();
    xtask(&refs)
}

fn read(k: &Kit) -> String {
    fs::read_to_string(Path::new(&p(k, "OUT"))).unwrap()
}

#[test]
fn the_shared_notices_hold_the_native_texts_the_licences_and_the_rust_crates() {
    let k = kit(NATIVE, RUST, LOCK);
    let o = notices(&k, "shared", "linux");
    assert!(o.status.success(), "{}", err(&o));
    let t = read(&k);
    for needle in [
        "whisper.cpp and ggml",
        "LLVM OpenMP",
        "libstdc++",
        "As an exception, if, as a result",
        "Copyright (c) 2023-2026 The ggml authors",
        "https://crates.io/crates/symphonia/0.5.4",
        "Mozilla Public License 2.0",
    ] {
        assert!(t.contains(needle), "missing {needle:?}");
    }
    assert!(!t.contains("linux-only"), "the markers are not output");
}

#[test]
fn macos_has_no_libstdcxx_entry_and_the_static_archive_no_rust_section() {
    let k = kit(NATIVE, RUST, LOCK);
    assert!(notices(&k, "shared", "macos").status.success());
    assert!(!read(&k).contains("libstdc++"));
    assert!(notices(&k, "static", "linux").status.success());
    let t = read(&k);
    assert!(
        t.contains("libstdc++") && !t.contains("crates.io"),
        "the object has C and C++ only"
    );
}

#[test]
fn an_mpl_crate_in_the_lock_that_the_notices_do_not_link_by_exact_version_fails() {
    // symphonia-core is at 0.5.5 in the lock but the Rust section says 0.5.4.
    let stale = RUST.replace(
        "symphonia-core 0.5.5: <https://crates.io/crates/symphonia-core/0.5.5>",
        "symphonia-core 0.5.4: <https://crates.io/crates/symphonia-core/0.5.4>",
    );
    let k = kit(NATIVE, &stale, LOCK);
    let o = notices(&k, "shared", "linux");
    assert!(!o.status.success());
    assert!(
        err(&o).contains("symphonia-core") && err(&o).contains("0.5.5"),
        "{}",
        err(&o)
    );
}

#[test]
fn a_missing_libomp_or_exception_text_fails() {
    let no_omp = NATIVE.replace("LLVM OpenMP (", "something else (");
    assert!(!notices(&kit(&no_omp, RUST, LOCK), "shared", "linux")
        .status
        .success());
    let k = kit(NATIVE, RUST, LOCK);
    fs::write(k.d.path().join("llvm.txt"), "Apache only\n").unwrap();
    let o = notices(&k, "shared", "linux");
    assert!(!o.status.success());
    assert!(err(&o).contains("LLVM"), "{}", err(&o));
}

#[test]
fn linux_without_the_libstdcxx_entry_fails() {
    let no_gcc = NATIVE.replace("libstdc++", "nothing");
    let o = notices(&kit(&no_gcc, RUST, LOCK), "static", "linux");
    assert!(!o.status.success());
    assert!(err(&o).contains("libstdc++"), "{}", err(&o));
}

#[test]
fn our_own_crates_are_not_listed_as_third_party() {
    let own = format!("{RUST}- sussurrante-whisper-core 0.0.0: <https://crates.io/crates/sussurrante-whisper-core/0.0.0>\n");
    let o = notices(&kit(NATIVE, &own, LOCK), "shared", "linux");
    assert!(!o.status.success());
    assert!(err(&o).contains("sussurrante-whisper"), "{}", err(&o));
}

#[test]
fn the_shared_notices_name_the_rust_standard_library() {
    let no_std = RUST.replace(
        "Rust standard library (MIT OR Apache-2.0)",
        "something else",
    );
    let o = notices(&kit(NATIVE, &no_std, LOCK), "shared", "linux");
    assert!(!o.status.success());
    assert!(err(&o).contains("standard library"), "{}", err(&o));
}
