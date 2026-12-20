//! A shared library with an unresolved symbol loads fine until the first call into it. The
//! engine is linked in statically, so nothing may stay undefined: fail the link instead.
fn main() {
    println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined");
    // Belt and braces with the version script rustc writes for a cdylib: nothing from the
    // static archives (whisper.cpp, ggml, libomp) is ever exported (ADR 0004).
    println!("cargo:rustc-cdylib-link-arg=-Wl,--exclude-libs,ALL");
}
