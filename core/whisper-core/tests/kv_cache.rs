//! The self-attention KV cache under the beam-5 profile (ADR 0010, #37): the engine reports
//! its size when it allocates, and the beam grows it on the first call. The figures for every
//! model are measured by `examples/kv_cache.rs`; this test keeps the mechanism honest on `base`.
// Linux only: the probe interposes `posix_memalign` in the test binary, which ggml calls on
// Linux (macOS's two-level namespace does not route ggml's allocations through it, #38). The
// figures are the engine's own and do not depend on the target.
#![cfg(target_os = "linux")]
#[path = "support/alloc_probe.rs"]
mod alloc_probe;
mod support;
use support::*;
use sussurrante_whisper_core::engine::{set_kv_log_capture, take_kv_log};
use sussurrante_whisper_core::{Adapter, Call, Model};

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn the_engine_reports_the_kv_caches_and_the_beam_recreates_the_self_cache() {
    set_kv_log_capture(true);
    let model = Model::load(&base_model()).unwrap();
    let at_load = take_kv_log();
    let load_allocs = alloc_probe::take_big_allocations();
    // base: n_text_state 512 * n_text_layer 6 * pad(n_text_ctx 448, 256) = 512 * 2 (K, V) * 2 B (f16).
    assert!(at_load.contains("kv self size  =    6.29 MB"), "{at_load}");
    assert!(at_load.contains("kv cross size ="), "{at_load}");

    let env = model.transcribe_file(
        jfk_wav().to_str().map(std::path::Path::new).unwrap(),
        r#"{"threads":4}"#,
        Call {
            adapter: Adapter::Library,
            started: std::time::Instant::now(),
            load_ms: None,
        },
    );
    assert!(env.contains(r#""ok":true"#), "{env}");
    // The engine's own 1x figure, found among the allocations of the load...
    let one = 512 * 6 * 512 * 2 * 2; // n_text_state * n_text_layer * pad(n_text_ctx) * K,V * f16
    assert!(
        load_allocs.iter().any(|a| a.abs_diff(one) < 4096),
        "{load_allocs:?}"
    );
    // ...and the beam's first call allocates the cache again at (decoders + 2) = 7 times that.
    let first_call = alloc_probe::take_big_allocations();
    assert!(
        first_call.iter().any(|a| a.abs_diff(7 * one) < 4096),
        "the first beam-5 call should allocate a self-attention cache of {} B: {first_call:?}",
        7 * one
    );
    // Once: the next call reuses it.
    let second = model.transcribe_file(
        jfk_wav().to_str().map(std::path::Path::new).unwrap(),
        r#"{"threads":4}"#,
        Call {
            adapter: Adapter::Library,
            started: std::time::Instant::now(),
            load_ms: None,
        },
    );
    assert!(second.contains(r#""ok":true"#));
    let again = alloc_probe::take_big_allocations();
    assert!(
        !again.iter().any(|a| a.abs_diff(7 * one) < 4096),
        "the second call grew the cache again: {again:?}"
    );
}
