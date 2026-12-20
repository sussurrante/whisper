//! macOS: ld64 exports every default-visibility global of an executable, and the statically
//! linked libomp (and ggml) have hundreds. Nothing loads into the CLI, but ADR 0004 says the
//! core exports no OpenMP symbol, so the CLI exports only what an executable must.
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let list = std::path::Path::new(&env::var("OUT_DIR").unwrap()).join("exports.txt");
        fs::write(&list, "__mh_execute_header\n").unwrap();
        println!(
            "cargo:rustc-link-arg-bins=-Wl,-exported_symbols_list,{}",
            list.display()
        );
    }
}
