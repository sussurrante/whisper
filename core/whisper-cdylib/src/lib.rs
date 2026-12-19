//! The FFI adapter's side: the Native core as a shared library behind a deliberately small
//! JSON C ABI (ADR 0002). Options go in and envelopes come out as UTF-8 JSON strings; every
//! returned string must be released with `wsp_string_free`. Progress and abort callbacks
//! arrive with their own ticket.
//!
//! ```c
//! char      *wsp_info(void);
//! wsp_model *wsp_model_load(const char *path, char **error_envelope);
//! char      *wsp_transcribe_file(wsp_model *model, const char *path, const char *options_json);
//! void       wsp_model_free(wsp_model *model);
//! void       wsp_string_free(char *s);
//! ```
//!
//! A Rust panic never crosses the boundary: it becomes an `internal` failure envelope.
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::time::Instant;
use sussurrante_whisper_core::{failure_envelope, info_json, Adapter, Call, Error, Model};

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
    let started = Instant::now();
    out(catch_unwind(AssertUnwindSafe(|| {
        let Some(model) = model.as_ref() else {
            return failure_envelope(&Error::new("internal", "NULL model handle"));
        };
        let Some(path) = utf8(path) else {
            return failure_envelope(&Error::new(
                "audio_unreadable",
                "the audio path is NULL or not UTF-8",
            ));
        };
        let Some(options) = (if options_json.is_null() {
            Some("{}")
        } else {
            utf8(options_json)
        }) else {
            return failure_envelope(&Error::new("invalid_options", "the options are not UTF-8"));
        };
        model.0.transcribe_file(
            Path::new(path),
            options,
            Call {
                adapter: Adapter::Ffi,
                started,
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
