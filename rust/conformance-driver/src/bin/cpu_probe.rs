//! The smallest program that links the crate and reaches the Native core: it asks the crate to
//! load a model that does not exist and prints the error category it got.
//!
//! It exists for `.github/scripts/rust-cpu-probe.sh`, which runs it under QEMU with a CPU model
//! below the target's ISA baseline (#61, #25's addendum). The static object's C and C++
//! initialisers run before `main` in this binary, as in any program that links the crate: the
//! binary printing anything at all proves none of them executed an instruction the CPU lacks.
//! On a CPU that meets the baseline the category is `model_missing` (the check passed and the load
//! got as far as the file); below it, `cpu_unsupported` (the check refused, no ggml call).
use sussurrante_whisper::Whisper;

fn main() {
    match Whisper::new().load("/nonexistent/ggml-probe.bin") {
        Ok(_) => {
            eprintln!("cpu_probe: loaded a model that cannot exist");
            std::process::exit(2);
        }
        Err(e) => println!("{}", e.category().code()),
    }
}
