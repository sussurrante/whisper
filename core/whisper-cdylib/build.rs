//! A shared library with an unresolved symbol loads fine until the first call into it. The
//! engine is linked in statically, so nothing may stay undefined: fail the link instead.
fn main() {
    println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined");
    // Belt and braces with the version script rustc writes for a cdylib. `--exclude-libs,ALL`
    // makes every symbol that comes from a static archive (whisper.cpp, ggml, libomp)
    // local to the library, even if a future version script were looser (ADR 0004).
    println!("cargo:rustc-cdylib-link-arg=-Wl,--exclude-libs,ALL");
}
