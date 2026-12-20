//! The FFI adapter's side: the Native core as a shared library behind a deliberately small
//! JSON C ABI (ADR 0002). Options go in and envelopes come out as UTF-8 JSON strings; every
//! returned string must be released with `wsp_string_free`. The abort callback
//! (`wsp_transcribe_file_run`) returns non-zero to stop the run; it fires only on the calling
//! thread, and must not throw or unwind. Progress arrives with its own ticket.
//!
//! ```c
//! char      *wsp_info(void);
//! wsp_model *wsp_model_load(const char *path, char **error_envelope);
//! char      *wsp_transcribe_file(wsp_model *model, const char *path, const char *options_json);
//! char      *wsp_transcribe_file_run(wsp_model *model, const char *path, const char *options_json,
//!                                    const char *run_json, int (*abort)(void *), void *user_data);
//! char      *wsp_transcribe_buffer(wsp_model *model, const uint8_t *data, size_t len,
//!                                  const char *options_json, const char *run_json,
//!                                  int (*abort)(void *), void *user_data);
//! char      *wsp_transcribe_samples(wsp_model *model, const float *samples, size_t len,
//!                                   const char *options_json, const char *run_json,
//!                                   int (*abort)(void *), void *user_data);
//! void       wsp_model_free(wsp_model *model);
//! void       wsp_string_free(char *s);
//! ```
//!
//! A Rust panic never crosses the boundary: it becomes an `internal` failure envelope.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;
use sussurrante_whisper_core::{
    engine::check_sample_count, failure_envelope, info_json, Adapter, AudioInput, Call, Error,
    Model,
};

/// An opaque model handle.
pub struct WspModel(Model);

fn out(s: String) -> *mut c_char {
    // JSON never holds a raw NUL (it is escaped), so this does not fail.
    CString::new(s).map_or(std::ptr::null_mut(), CString::into_raw)
}

fn internal() -> String {
    failure_envelope(&Error::new("internal", "panic in the native core"))
}

unsafe fn utf8<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        CStr::from_ptr(p).to_str().ok()
    }
}

#[no_mangle]
pub extern "C" fn wsp_info() -> *mut c_char {
    out(catch_unwind(info_json).unwrap_or_else(|_| internal()))
}

/// Load a model. On failure returns NULL and, if `error_envelope` is not NULL, stores a
/// failure envelope there (free it with `wsp_string_free`).
///
/// # Safety
/// `path` must be a NUL-terminated string or NULL; `error_envelope` NULL or writable.
#[no_mangle]
pub unsafe extern "C" fn wsp_model_load(
    path: *const c_char,
    error_envelope: *mut *mut c_char,
) -> *mut WspModel {
    let loaded = catch_unwind(AssertUnwindSafe(|| match utf8(path) {
        Some(p) => Model::load(Path::new(p)).map_err(|e| failure_envelope(&e)),
        None => Err(failure_envelope(&Error::new(
            "model_missing",
            "the model path is NULL or not UTF-8",
        ))),
    }))
    .unwrap_or_else(|_| Err(internal()));
    match loaded {
        Ok(m) => Box::into_raw(Box::new(WspModel(m))),
        Err(envelope) => {
            if !error_envelope.is_null() {
                *error_envelope = out(envelope);
            }
            std::ptr::null_mut()
        }
    }
}

/// Transcribe an audio file; always returns an envelope string.
///
/// # Safety
/// `model` from `wsp_model_load`; `path` and `options_json` NUL-terminated (options may be NULL).
#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_file(
    model: *const WspModel,
    path: *const c_char,
    options_json: *const c_char,
) -> *mut c_char {
    wsp_transcribe_file_run(
        model,
        path,
        options_json,
        std::ptr::null(),
        None,
        std::ptr::null_mut(),
    )
}

/// The host's abort callback: non-zero stops the run.
pub type AbortCallback = extern "C" fn(*mut c_void) -> c_int;

/// As `wsp_transcribe_file`, with run parameters: `run_json` is `{"timeout_ms":…,
/// "external_decoder":…}` (NULL means `{}`), and `abort` is polled at the engine's
/// checkpoints on the calling thread with `user_data` (NULL means no hook). The timeout is
/// counted from this call. A stopped run is a `timeout` or `aborted` failure envelope.
///
/// # Safety
/// As `wsp_transcribe_file`; `run_json` NULL or NUL-terminated; `abort` must not throw or
/// unwind, and `user_data` must stay valid for the call.
#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_file_run(
    model: *const WspModel,
    path: *const c_char,
    options_json: *const c_char,
    run_json: *const c_char,
    abort: Option<AbortCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    shell(
        model,
        options_json,
        run_json,
        abort,
        user_data,
        |m, o, r, a, c| {
            let Some(path) = utf8(path) else {
                return failure_envelope(&Error::new(
                    "audio_unreadable",
                    "the audio path is NULL or not UTF-8",
                ));
            };
            m.transcribe_with(AudioInput::File(Path::new(path)), o, r, a, c)
        },
    )
}

/// Transcribe audio held in memory: a whole file, recognised by content. Run parameters and the
/// abort callback are as for `wsp_transcribe_file_run`.
///
/// # Safety
/// As `wsp_transcribe_file_run`; `data` points at `len` readable bytes (NULL only when `len`
/// is 0).
#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_buffer(
    model: *const WspModel,
    data: *const u8,
    len: usize,
    options_json: *const c_char,
    run_json: *const c_char,
    abort: Option<AbortCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    shell(
        model,
        options_json,
        run_json,
        abort,
        user_data,
        |m, o, r, a, c| {
            let bytes: &[u8] = match view(data, len) {
                Ok(b) => b,
                Err(e) => return failure_envelope(&e),
            };
            m.transcribe_with(AudioInput::Buffer(bytes), o, r, a, c)
        },
    )
}

/// Transcribe samples: 16 kHz mono f32, taken as they are (no detection, no decoding). Run
/// parameters and the abort callback are as for `wsp_transcribe_file_run`.
///
/// # Safety
/// As `wsp_transcribe_file_run`; `samples` points at `len` readable, aligned floats (NULL only
/// when `len` is 0).
#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_samples(
    model: *const WspModel,
    samples: *const f32,
    len: usize,
    options_json: *const c_char,
    run_json: *const c_char,
    abort: Option<AbortCallback>,
    user_data: *mut c_void,
) -> *mut c_char {
    shell(
        model,
        options_json,
        run_json,
        abort,
        user_data,
        |m, o, r, a, c| {
            // The engine indexes samples with an `int`: refuse before looking at the memory.
            if let Err(e) = check_sample_count(len) {
                return failure_envelope(&e);
            }
            let s: &[f32] = match view(samples, len) {
                Ok(s) => s,
                Err(e) => return failure_envelope(&e),
            };
            m.transcribe_with(AudioInput::Samples(s), o, r, a, c)
        },
    )
}

/// `len` elements at `ptr` as a slice, after the checks that make `from_raw_parts` sound to call:
/// a NULL pointer only with length 0, and a byte size that fits an `isize`.
unsafe fn view<'a, T>(ptr: *const T, len: usize) -> Result<&'a [T], Error> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err(Error::new(
            "internal",
            "NULL pointer with a non-zero length",
        ));
    }
    if len > isize::MAX as usize / std::mem::size_of::<T>() {
        return Err(Error::new(
            "audio_unsupported",
            format!("{len} elements are more than any buffer can hold"),
        ));
    }
    Ok(std::slice::from_raw_parts(ptr, len))
}

type Abort<'a> = Option<&'a dyn Fn() -> bool>;

/// The shared shell of the transcribe functions: the handle, the two JSON strings, the abort
/// hook and the panic guard.
unsafe fn shell(
    model: *const WspModel,
    options_json: *const c_char,
    run_json: *const c_char,
    abort: Option<AbortCallback>,
    user_data: *mut c_void,
    f: impl FnOnce(&Model, &str, &str, Abort, Call) -> String,
) -> *mut c_char {
    let started = Instant::now();
    out(catch_unwind(AssertUnwindSafe(|| {
        let Some(model) = model.as_ref() else {
            return failure_envelope(&Error::new("internal", "NULL model handle"));
        };
        let Some(options) = (if options_json.is_null() {
            Some("{}")
        } else {
            utf8(options_json)
        }) else {
            return failure_envelope(&Error::new("invalid_options", "the options are not UTF-8"));
        };
        let Some(run) = (if run_json.is_null() {
            Some("{}")
        } else {
            utf8(run_json)
        }) else {
            return failure_envelope(&Error::new(
                "invalid_options",
                "the run parameters are not UTF-8",
            ));
        };
        let hook = abort.map(|f| move || f(user_data) != 0);
        f(
            &model.0,
            options,
            run,
            hook.as_ref().map(|h| h as &dyn Fn() -> bool),
            Call {
                adapter: Adapter::Ffi,
                started,
                load_ms: None,
            },
        )
    }))
    .unwrap_or_else(|_| internal()))
}

/// # Safety
/// `model` from `wsp_model_load`, freed once, or NULL.
#[no_mangle]
pub unsafe extern "C" fn wsp_model_free(model: *mut WspModel) {
    if !model.is_null() {
        drop(Box::from_raw(model));
    }
}

/// # Safety
/// `s` returned by this library, freed once, or NULL.
#[no_mangle]
pub unsafe extern "C" fn wsp_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}
