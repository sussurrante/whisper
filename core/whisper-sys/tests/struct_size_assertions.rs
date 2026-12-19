//! The shim's `_Static_assert`s must fail the build when upstream's layout moves.
//! Simulated by compiling the shim against a wrong expected size.
use std::process::Command;

fn compile_shim(source: &str) -> (bool, String) {
    let engine = env!("WHISPER_ENGINE_SRC");
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("wsp-sizes-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shim.cpp");
    std::fs::write(&file, source).unwrap();
    let out = Command::new("c++")
        .args(["-fsyntax-only", "-std=c++17", "-I"])
        .arg(format!("{engine}/include"))
        .arg("-I")
        .arg(format!("{engine}/ggml/include"))
        .arg(&file)
        .output()
        .expect("cc");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn shim() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/shim/shim.cpp")).unwrap()
}

#[test]
fn the_shim_compiles_against_the_pinned_layout() {
    let (ok, err) = compile_shim(&shim());
    assert!(ok, "{err}");
}

#[test]
fn a_moved_full_params_layout_fails_the_build() {
    let moved = shim().replace(
        "sizeof(struct whisper_full_params) == 304",
        "sizeof(struct whisper_full_params) == 312",
    );
    let (ok, err) = compile_shim(&moved);
    assert!(
        !ok && err.contains("whisper_full_params layout moved"),
        "{err}"
    );
}

#[test]
fn a_moved_context_params_layout_fails_the_build() {
    let moved = shim().replace(
        "sizeof(struct whisper_context_params) == 48",
        "sizeof(struct whisper_context_params) == 56",
    );
    let (ok, err) = compile_shim(&moved);
    assert!(
        !ok && err.contains("whisper_context_params layout moved"),
        "{err}"
    );
}
