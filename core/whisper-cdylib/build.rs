//! A shared library with an unresolved symbol loads fine until the first call into it. The
//! engine is linked in statically, so nothing may stay undefined: fail the link instead.
fn main() {
    println!("cargo:rustc-cdylib-link-arg=-Wl,--no-undefined");
}
