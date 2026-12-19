//! Hand-written declarations. Only functions with scalar/pointer arguments cross here;
//! every by-value whisper.cpp struct stays inside shim/shim.c.
#![allow(non_camel_case_types)]
use std::os::raw::{c_char, c_int, c_void};

#[repr(C)]
pub struct whisper_context {
    _p: [u8; 0],
}
#[repr(C)]
pub struct whisper_state {
    _p: [u8; 0],
}

pub type whisper_progress_callback =
    Option<unsafe extern "C" fn(*mut whisper_context, *mut whisper_state, c_int, *mut c_void)>;
pub type ggml_abort_callback = Option<unsafe extern "C" fn(*mut c_void) -> bool>;

extern "C" {
    pub fn wsp_shim_check_version() -> c_int;
    pub fn wsp_shim_silence_logs();
    pub fn wsp_shim_init(path: *const c_char) -> *mut whisper_context;
    pub fn wsp_shim_full(
        ctx: *mut whisper_context,
        samples: *const f32,
        n_samples: c_int,
        n_threads: c_int,
        language: *const c_char,
        initial_prompt: *const c_char,
        progress_cb: whisper_progress_callback,
        progress_ud: *mut c_void,
        abort_cb: ggml_abort_callback,
        abort_ud: *mut c_void,
    ) -> c_int;

    pub fn whisper_free(ctx: *mut whisper_context);
    pub fn whisper_version() -> *const c_char;
    pub fn whisper_print_system_info() -> *const c_char;
    pub fn whisper_full_n_segments(ctx: *mut whisper_context) -> c_int;
    pub fn whisper_full_get_segment_t0(ctx: *mut whisper_context, i: c_int) -> i64;
    pub fn whisper_full_get_segment_t1(ctx: *mut whisper_context, i: c_int) -> i64;
    pub fn whisper_full_get_segment_text(ctx: *mut whisper_context, i: c_int) -> *const c_char;
    pub fn whisper_full_lang_id(ctx: *mut whisper_context) -> c_int;
    pub fn whisper_lang_str(id: c_int) -> *const c_char;
    pub fn whisper_lang_id(lang: *const c_char) -> c_int;
}
