//! Spike Native core: decode + resample + whisper.cpp behind a JSON-shaped API.
use serde::{Deserialize, Serialize};
use std::cell::UnsafeCell;
use std::ffi::{c_void, CStr, CString};
use std::os::raw::c_int;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, Once};
use std::thread::ThreadId;
use std::time::Instant;
use wsp_whisper_sys as sys;

mod audio;

pub const CORE_VERSION: &str = "0.0.0-spike";

#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
}
impl Error {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Error { code, message: message.into() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub threads: Option<u32>,
    #[serde(default)]
    pub prompt: Option<String>,
}

impl Options {
    pub fn from_json(s: &str) -> Result<Self, Error> {
        let s = if s.trim().is_empty() { "{}" } else { s };
        serde_json::from_str(s).map_err(|e| Error::new("invalid_options", e.to_string()))
    }
}

/// The spec's result serialisation: nothing run-dependent may appear here.
#[derive(Debug, Serialize)]
pub struct Transcript {
    pub text: String,
    pub language: String,
    pub segments: Vec<Segment>,
}
#[derive(Debug, Serialize)]
pub struct Segment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// Run-dependent diagnostics, kept out of the result.
#[derive(Debug, Default, Serialize)]
pub struct Diag {
    pub threads: u32,
    pub samples: usize,
    pub decode_ms: u128,
    pub infer_ms: u128,
    pub progress_calls: u64,
    pub abort_calls: u64,
    pub offthread_progress: u64,
    pub offthread_abort: u64,
    pub aborted: bool,
}

pub enum Input<'a> {
    Path(&'a Path),
    Buffer(&'a [u8]),
    /// 16 kHz mono f32, no decoding.
    Samples(&'a [f32]),
}

pub trait Hooks {
    fn progress(&mut self, _percent: i32) {}
    fn should_abort(&mut self) -> bool {
        false
    }
}
pub struct NoHooks;
impl Hooks for NoHooks {}

static INIT: Once = Once::new();
static mut VERSION_OK: bool = false;

fn global_init() -> Result<(), Error> {
    INIT.call_once(|| unsafe {
        sys::wsp_shim_silence_logs();
        VERSION_OK = sys::wsp_shim_check_version() == 0;
    });
    if unsafe { VERSION_OK } {
        Ok(())
    } else {
        Err(Error::new("version_mismatch", format!("whisper.cpp {} is not the pinned version", engine_version())))
    }
}

pub fn engine_version() -> String {
    unsafe { CStr::from_ptr(sys::whisper_version()) }.to_string_lossy().into_owned()
}

pub fn info_json() -> String {
    let _ = global_init();
    let sysinfo = unsafe { CStr::from_ptr(sys::whisper_print_system_info()) }.to_string_lossy().into_owned();
    serde_json::json!({
        "core_version": CORE_VERSION,
        "whisper_version": engine_version(),
        "system_info": sysinfo.trim(),
        "target": format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS),
    })
    .to_string()
}

pub struct Model {
    ctx: *mut sys::whisper_context,
    lock: Mutex<()>,
    pub load_ms: u128,
}
unsafe impl Send for Model {}
unsafe impl Sync for Model {}

impl Drop for Model {
    fn drop(&mut self) {
        unsafe { sys::whisper_free(self.ctx) }
    }
}

struct CbState {
    owner: ThreadId,
    hooks: UnsafeCell<*mut (dyn Hooks + 'static)>,
    aborted: AtomicBool,
    progress_calls: AtomicU64,
    abort_calls: AtomicU64,
    offthread_progress: AtomicU64,
    offthread_abort: AtomicU64,
}

unsafe extern "C" fn progress_tramp(_c: *mut sys::whisper_context, _s: *mut sys::whisper_state, p: c_int, ud: *mut c_void) {
    let st = &*(ud as *const CbState);
    st.progress_calls.fetch_add(1, Relaxed);
    if std::thread::current().id() != st.owner {
        st.offthread_progress.fetch_add(1, Relaxed);
        return;
    }
    let h = *st.hooks.get();
    let _ = catch_unwind(AssertUnwindSafe(|| (*h).progress(p)));
}

unsafe extern "C" fn abort_tramp(ud: *mut c_void) -> bool {
    let st = &*(ud as *const CbState);
    st.abort_calls.fetch_add(1, Relaxed);
    if std::thread::current().id() != st.owner {
        // Never call into the host language from a worker thread: answer from the cached flag.
        st.offthread_abort.fetch_add(1, Relaxed);
        return st.aborted.load(Relaxed);
    }
    if st.aborted.load(Relaxed) {
        return true;
    }
    let h = *st.hooks.get();
    let a = catch_unwind(AssertUnwindSafe(|| (*h).should_abort())).unwrap_or(true);
    if a {
        st.aborted.store(true, Relaxed);
    }
    a
}

impl Model {
    pub fn load(path: &Path) -> Result<Model, Error> {
        global_init()?;
        let c = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| Error::new("model_load_failed", "path contains NUL"))?;
        let t = Instant::now();
        let ctx = unsafe { sys::wsp_shim_init(c.as_ptr()) };
        if ctx.is_null() {
            return Err(Error::new("model_load_failed", format!("could not load model {}", path.display())));
        }
        Ok(Model { ctx, lock: Mutex::new(()), load_ms: t.elapsed().as_millis() })
    }

    pub fn transcribe(&self, input: Input, opts: &Options, hooks: &mut dyn Hooks) -> Result<(Transcript, Diag), Error> {
        let mut diag = Diag::default();
        let t = Instant::now();
        let owned;
        let pcm: &[f32] = match input {
            Input::Samples(s) => s,
            Input::Path(p) => {
                owned = audio::decode_path(p)?;
                &owned
            }
            Input::Buffer(b) => {
                owned = audio::decode_buffer(b)?;
                &owned
            }
        };
        diag.decode_ms = t.elapsed().as_millis();
        diag.samples = pcm.len();
        if pcm.is_empty() {
            return Err(Error::new("audio_corrupt", "no audio samples"));
        }

        let lang = opts.language.clone().unwrap_or_else(|| "auto".into());
        if lang != "auto" {
            let cl = CString::new(lang.clone()).map_err(|_| Error::new("invalid_options", "bad language"))?;
            if unsafe { sys::whisper_lang_id(cl.as_ptr()) } < 0 {
                return Err(Error::new("invalid_options", format!("unknown language '{lang}'")));
            }
        }
        let threads = opts.threads.unwrap_or_else(|| {
            std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1).min(4)
        });
        if threads == 0 || threads > 256 {
            return Err(Error::new("invalid_options", "threads must be 1..=256"));
        }
        diag.threads = threads;
        let c_lang = CString::new(lang).unwrap();
        let c_prompt = match &opts.prompt {
            Some(p) => Some(CString::new(p.as_str()).map_err(|_| Error::new("invalid_options", "prompt contains NUL"))?),
            None => None,
        };

        // Erase the borrow's lifetime for the duration of the call only.
        let hooks_ptr: *mut (dyn Hooks + '_) = hooks;
        let hooks_ptr: *mut (dyn Hooks + 'static) = unsafe { std::mem::transmute(hooks_ptr) };
        let st = CbState {
            owner: std::thread::current().id(),
            hooks: UnsafeCell::new(hooks_ptr),
            aborted: AtomicBool::new(false),
            progress_calls: AtomicU64::new(0),
            abort_calls: AtomicU64::new(0),
            offthread_progress: AtomicU64::new(0),
            offthread_abort: AtomicU64::new(0),
        };
        let ud = &st as *const CbState as *mut c_void;

        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let t = Instant::now();
        let rc = unsafe {
            sys::wsp_shim_full(
                self.ctx,
                pcm.as_ptr(),
                pcm.len() as c_int,
                threads as c_int,
                c_lang.as_ptr(),
                c_prompt.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
                Some(progress_tramp),
                ud,
                Some(abort_tramp),
                ud,
            )
        };
        diag.infer_ms = t.elapsed().as_millis();
        diag.progress_calls = st.progress_calls.load(Relaxed);
        diag.abort_calls = st.abort_calls.load(Relaxed);
        diag.offthread_progress = st.offthread_progress.load(Relaxed);
        diag.offthread_abort = st.offthread_abort.load(Relaxed);
        diag.aborted = st.aborted.load(Relaxed);
        if diag.aborted {
            return Err(Error::new("aborted", format!("aborted (whisper_full rc={rc})")));
        }
        if rc != 0 {
            return Err(Error::new("inference_failed", format!("whisper_full returned {rc}")));
        }

        let n = unsafe { sys::whisper_full_n_segments(self.ctx) };
        let mut segments = Vec::with_capacity(n as usize);
        let mut text = String::new();
        for i in 0..n {
            let s = unsafe { CStr::from_ptr(sys::whisper_full_get_segment_text(self.ctx, i)) }.to_string_lossy().into_owned();
            text.push_str(&s);
            segments.push(Segment {
                start_ms: unsafe { sys::whisper_full_get_segment_t0(self.ctx, i) } * 10,
                end_ms: unsafe { sys::whisper_full_get_segment_t1(self.ctx, i) } * 10,
                text: s.trim().to_string(),
            });
        }
        let lid = unsafe { sys::whisper_full_lang_id(self.ctx) };
        let language = if lid >= 0 {
            unsafe { CStr::from_ptr(sys::whisper_lang_str(lid)) }.to_string_lossy().into_owned()
        } else {
            String::new()
        };
        Ok((Transcript { text: text.trim().to_string(), language, segments }, diag))
    }
}

/// The envelope every adapter emits. `result` is the conformance payload.
pub fn envelope(r: Result<(Transcript, Diag), Error>) -> String {
    match r {
        Ok((t, d)) => format!(
            r#"{{"ok":true,"result":{},"diag":{}}}"#,
            serde_json::to_string(&t).unwrap(),
            serde_json::to_string(&d).unwrap()
        ),
        Err(e) => format!(r#"{{"ok":false,"error":{}}}"#, serde_json::to_string(&e).unwrap()),
    }
}

pub fn error_json(e: &Error) -> String {
    format!(r#"{{"ok":false,"error":{}}}"#, serde_json::to_string(e).unwrap())
}
