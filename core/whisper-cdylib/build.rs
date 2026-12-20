//! A shared library with an unresolved symbol loads fine until the first call into it. The
//! engine is linked in statically, so nothing may stay undefined: fail the link instead.
fn main() {
    // Linux (GNU ld/lld). macOS's linker already rejects undefined symbols in a dylib, and rustc
    // gives a cdylib an exported-symbols list there, so only the `wsp_*` functions are exported.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined");
        // Belt and braces with the version script rustc writes for a cdylib.
        // `--exclude-libs,ALL` makes every symbol that comes from a static archive
        // (whisper.cpp, ggml, libomp, libstdc++) local to the library (ADR 0004).
        println!("cargo:rustc-cdylib-link-arg=-Wl,--exclude-libs,ALL");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Not the absolute path of the build directory: the id is what dlopen'ing hosts see.
        println!(
            "cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libsussurrante_whisper.dylib"
        );
    }
}
