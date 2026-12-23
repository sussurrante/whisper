# Prototype: laravel-rust 0.5.0's transcription extension point (#64)

Throwaway. Findings: `docs/planning/research/laravel-rust-transcription-extension-point.md`. Never promoted to production code.

The prototype is the test: `tests/extension_point.rs` has 15 assertions against the public API of `laravel-rust =0.5.0` (feature `ai`, no default features), with a loopback HTTP server standing in for a local Whisper engine and a `thread::sleep` for a CPU-bound call. Seams: `laravel::ai::{transcribe, custom_provider, failover}`, `Ai` config, `app.ai().extend`, `task::{spawn_blocking, timeout}`.

- `compile_fail/` shows that the transcription provider trait cannot be named from a package.
- `scripts/check_private_trait.sh` runs it (expects `cargo check` to fail) and writes `logs/compile_fail.log`.
- `logs/test.log`, `logs/environment.log`: results, toolchain and crate checksums.

Run (needs `rustc >= 1.99`; the first build compiles about 380 crates):

```sh
cargo test                          # in this directory
scripts/check_private_trait.sh
```

`target/` and `Cargo.lock` are git-ignored. Two tests pin framework behaviour that is probably a defect (timeouts and refused connections do not fail over); if a newer release fixes it they fail, and that is the signal to update the gap register.
