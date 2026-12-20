//! Hand-written declarations for the engine. Only functions with scalar or pointer
//! arguments cross here; every by-value whisper.cpp struct stays inside `shim/shim.c`.
#![allow(non_camel_case_types)]
use std::os::raw::{c_char, c_int, c_void};

pub mod isa;

/// The pinned engine commit (`engine.pin`), asserted against the source at build time.
pub const ENGINE_COMMIT: &str = env!("WHISPER_ENGINE_COMMIT");

#[repr(C)]
pub struct whisper_context {
    _p: [u8; 0],
}

extern "C" {
    pub fn wsp_shim_silence_logs();
    pub fn wsp_shim_init(path: *const c_char, short_read: *mut c_int) -> *mut whisper_context;
    pub fn wsp_shim_full(
        ctx: *mut whisper_context,
        samples: *const f32,
        n_samples: c_int,
        n_threads: c_int,
        language: *const c_char,
        initial_prompt: *const c_char,
        abort_cb: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
        abort_ud: *mut c_void,
    ) -> c_int;
    pub fn wsp_shim_detect_language(
        ctx: *mut whisper_context,
        samples: *const f32,
        n_samples: c_int,
        n_threads: c_int,
        probability: *mut f32,
    ) -> c_int;
    pub fn wsp_shim_capture_kv_logs(on: c_int);
    pub fn wsp_shim_take_kv_logs(out: *mut c_char, cap: usize) -> usize;
    pub fn wsp_shim_openmp_team_size(requested: c_int) -> c_int;
    pub fn wsp_shim_openmp_init(blocktime_ms: c_int);
    pub fn wsp_shim_profile_json(
        n_threads: c_int,
        language: *const c_char,
        initial_prompt: *const c_char,
        out: *mut c_char,
        cap: usize,
    ) -> usize;

    pub fn whisper_free(ctx: *mut whisper_context);
    pub fn whisper_print_system_info() -> *const c_char;
    pub fn whisper_is_multilingual(ctx: *mut whisper_context) -> c_int;
    pub fn whisper_full_n_segments(ctx: *mut whisper_context) -> c_int;
    pub fn whisper_full_get_segment_t0(ctx: *mut whisper_context, i: c_int) -> i64;
    pub fn whisper_full_get_segment_t1(ctx: *mut whisper_context, i: c_int) -> i64;
    pub fn whisper_full_get_segment_text(ctx: *mut whisper_context, i: c_int) -> *const c_char;
    pub fn whisper_full_lang_id(ctx: *mut whisper_context) -> c_int;
    pub fn whisper_lang_str(id: c_int) -> *const c_char;
    pub fn whisper_lang_id(lang: *const c_char) -> c_int;
}
