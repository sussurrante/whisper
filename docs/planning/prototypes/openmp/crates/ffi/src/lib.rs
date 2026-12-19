//! cdylib: the C ABI over wsp-core. Panics never cross the boundary.
use std::ffi::{c_char, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use wsp_core::{envelope, error_json, Error, Hooks, Input, Model, Options};

pub type ProgressCb = Option<unsafe extern "C" fn(i32, *mut c_void)>;
pub type AbortCb = Option<unsafe extern "C" fn(*mut c_void) -> bool>;

struct CHooks {
    progress: ProgressCb,
    abort: AbortCb,
    ud: *mut c_void,
}
impl Hooks for CHooks {
    fn progress(&mut self, p: i32) {
        if let Some(f) = self.progress {
            unsafe { f(p, self.ud) }
        }
    }
    fn should_abort(&mut self) -> bool {
        self.abort.map_or(false, |f| unsafe { f(self.ud) })
    }
}

fn out(s: String) -> *mut c_char {
    CString::new(s).map(|c| c.into_raw()).unwrap_or(std::ptr::null_mut())
}

fn guarded(f: impl FnOnce() -> String) -> *mut c_char {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(s) => out(s),
        Err(_) => out(error_json(&Error::new("internal", "panic in native core"))),
    }
}

unsafe fn cstr<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() { None } else { CStr::from_ptr(p).to_str().ok() }
}

#[no_mangle]
pub extern "C" fn wsp_info() -> *mut c_char {
    guarded(wsp_core::info_json)
}

#[no_mangle]
pub unsafe extern "C" fn wsp_model_load(path: *const c_char, error_json: *mut *mut c_char) -> *mut Model {
    let r = catch_unwind(AssertUnwindSafe(|| match cstr(path) {
        Some(p) => Model::load(Path::new(p)),
        None => Err(Error::new("model_load_failed", "null or non-UTF-8 path")),
    }));
    let r = r.unwrap_or_else(|_| Err(Error::new("internal", "panic in native core")));
    match r {
        Ok(m) => Box::into_raw(Box::new(m)),
        Err(e) => {
            if !error_json.is_null() {
                *error_json = out(error_json_of(&e));
            }
            std::ptr::null_mut()
        }
    }
}
fn error_json_of(e: &Error) -> String {
    error_json(e)
}

#[no_mangle]
pub unsafe extern "C" fn wsp_model_free(m: *mut Model) {
    if !m.is_null() {
        drop(Box::from_raw(m));
    }
}

unsafe fn run(m: *mut Model, opts: *const c_char, progress: ProgressCb, abort: AbortCb, ud: *mut c_void, input: impl FnOnce() -> Input<'static>) -> *mut c_char {
    guarded(|| {
        let Some(model) = m.as_ref() else { return error_json(&Error::new("invalid_handle", "null model")) };
        let opts = match Options::from_json(cstr(opts).unwrap_or("{}")) {
            Ok(o) => o,
            Err(e) => return error_json(&e),
        };
        let mut h = CHooks { progress, abort, ud };
        envelope(model.transcribe(input(), &opts, &mut h))
    })
}

#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_path(m: *mut Model, path: *const c_char, opts: *const c_char, p: ProgressCb, a: AbortCb, ud: *mut c_void) -> *mut c_char {
    let Some(path) = cstr(path) else { return out(error_json(&Error::new("audio_unreadable", "null path"))) };
    run(m, opts, p, a, ud, || Input::Path(Path::new(path)))
}

#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_buffer(m: *mut Model, data: *const u8, len: usize, opts: *const c_char, p: ProgressCb, a: AbortCb, ud: *mut c_void) -> *mut c_char {
    if data.is_null() { return out(error_json(&Error::new("audio_corrupt", "null buffer"))) }
    let b = std::slice::from_raw_parts(data, len);
    run(m, opts, p, a, ud, || Input::Buffer(b))
}

#[no_mangle]
pub unsafe extern "C" fn wsp_transcribe_samples(m: *mut Model, s: *const f32, n: usize, opts: *const c_char, p: ProgressCb, a: AbortCb, ud: *mut c_void) -> *mut c_char {
    if s.is_null() { return out(error_json(&Error::new("audio_corrupt", "null samples"))) }
    let b = std::slice::from_raw_parts(s, n);
    run(m, opts, p, a, ud, || Input::Samples(b))
}

#[no_mangle]
pub unsafe extern "C" fn wsp_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}
