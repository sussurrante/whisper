//! The engine seam: the shim's Decoding profile and whisper.cpp calls.
use std::ffi::CString;
use sussurrante_whisper_sys as sys;

/// The engine's thread ceiling, `GGML_MAX_N_THREADS`: above it the engine hangs or throws.
pub const MAX_THREADS: i32 = 512;

/// The engine counts samples in an `int`: longer audio (about 37 hours) can't be indexed.
pub fn check_sample_count(n: usize) -> Result<(), Error> {
    if i32::try_from(n).is_err() {
        return Err(Error::new(
            "audio_unsupported",
            format!("{n} samples: audio longer than the engine can index (about 37 hours)"),
        ));
    }
    Ok(())
}

/// The effective Decoding profile (ADR 0010) as JSON: every field of both engine structs,
/// exactly as the shim assigns them for these transcription options. For the core's tests.
#[doc(hidden)]
pub fn effective_decoding_profile(
    threads: i32,
    language: Option<&str>,
    prompt: Option<&str>,
) -> String {
    let language = language.map(|s| CString::new(s).expect("no NUL in language"));
    let prompt = prompt.map(|s| CString::new(s).expect("no NUL in prompt"));
    let ptr = |c: &Option<CString>| c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
    let mut buf = vec![0u8; 8192];
    let n = unsafe {
        sys::wsp_shim_profile_json(
            threads,
            ptr(&language),
            ptr(&prompt),
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    assert!(n < buf.len(), "profile JSON truncated");
    buf.truncate(n);
    String::from_utf8(buf).expect("profile JSON is UTF-8")
}

/// Whether `code` is one of the engine's language codes (`g_lang`), not a name.
pub fn is_language_code(code: &str) -> bool {
    let shaped = (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase());
    let Ok(c) = CString::new(code) else {
        return false;
    };
    shaped
        && unsafe {
            let id = sys::whisper_lang_id(c.as_ptr());
            id >= 0
                && std::ffi::CStr::from_ptr(sys::whisper_lang_str(id)).to_bytes() == code.as_bytes()
        }
}

use crate::error::Error;
use crate::transcript::RawSegment;
use std::ffi::CStr;
use std::path::Path;
use std::sync::Once;

/// The engine context: one loaded model. Not thread safe, so `Model` serialises access.
pub struct Context {
    ptr: *mut sys::whisper_context,
    pub multilingual: bool,
}

unsafe impl Send for Context {}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe { sys::whisper_free(self.ptr) }
    }
}

/// The OpenMP runtime's blocktime, in ms, that the core sets before the first parallel
/// region; `-1` sets nothing and leaves libomp's default (200 ms of spinning after a parallel
/// region, which an operator can still change with `KMP_BLOCKTIME`).
///
/// ADR 0004 wanted 0, so that an idle worker never spins when several processes share the
/// cores. Its release requirement was that this costs a single process at most 5 %: measured
/// on the CI runner (4 vCPUs) it cost 5.3 %, 4.9 %, 5.2 % and, on a faster runner, 2.2 % in four runs (`base`, 4 threads, the worst case: larger models likely cost less), so the default came back.
/// Setting 0 is changing this constant; `examples/openmp_blocktime.rs` re-measures it.
const BLOCKTIME_MS: i32 = -1;

/// The threads a team of `requested` really gets: what was asked, unless the host's OpenMP
/// environment (`OMP_THREAD_LIMIT`, `KMP_ALL_THREADS`...) caps it. Needs the runtime to be
/// initialised, which `init` does.
pub fn effective_threads(requested: u32) -> u32 {
    init();
    let n =
        unsafe { sys::wsp_shim_openmp_team_size(requested.clamp(1, MAX_THREADS as u32) as i32) };
    (n.max(1) as u32).min(requested)
}

/// Only the blocktime benchmark moves it (`0`, or `-1` for libomp's own default), and only before the
/// first engine call: the runtime is configured once per process.
static BLOCKTIME_OVERRIDE: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(BLOCKTIME_MS);

#[doc(hidden)]
pub fn set_blocktime_for_benchmark(ms: i32) {
    BLOCKTIME_OVERRIDE.store(ms, std::sync::atomic::Ordering::SeqCst);
}

/// Keep the engine's KV-cache log lines, for measurement (before the model is loaded: the
/// engine reports its caches while it allocates them). Nothing else of the logs is kept.
#[doc(hidden)]
pub fn set_kv_log_capture(on: bool) {
    init();
    unsafe { sys::wsp_shim_capture_kv_logs(on.into()) }
}

/// The captured KV-cache lines since the last call.
#[doc(hidden)]
pub fn take_kv_log() -> String {
    let mut buf = vec![0u8; 65536];
    let n = unsafe { sys::wsp_shim_take_kv_logs(buf.as_mut_ptr().cast(), buf.len()) };
    buf.truncate(n);
    String::from_utf8_lossy(&buf).into_owned()
}

fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        sys::wsp_shim_silence_logs();
        sys::wsp_shim_openmp_init(BLOCKTIME_OVERRIDE.load(std::sync::atomic::Ordering::SeqCst));
    });
}

/// ggml model files start with the magic `0x67676d6c`, stored little-endian.
const GGML_MAGIC: &[u8; 4] = b"lmgg";

impl Context {
    pub fn load(path: &Path) -> Result<Context, Error> {
        init();
        let mut magic = [0u8; 4];
        let read = std::fs::File::open(path)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic));
        match read {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::new(
                    "model_missing",
                    format!("{}: no such file", path.display()),
                ))
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(Error::new(
                    "model_format_unsupported",
                    format!("{}: too short to be a ggml model", path.display()),
                ))
            }
            Err(e) => {
                return Err(Error::new(
                    "model_load_failed",
                    format!("{}: {e}", path.display()),
                ))
            }
            Ok(()) if &magic != GGML_MAGIC => {
                return Err(Error::new(
                    "model_format_unsupported",
                    format!("{}: not a ggml model", path.display()),
                ))
            }
            Ok(()) => {}
        }
        let c = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| Error::new("model_load_failed", "path contains a NUL byte"))?;
        let mut short_read = 0;
        let ptr = unsafe { sys::wsp_shim_init(c.as_ptr(), &mut short_read) };
        if short_read != 0 {
            return Err(Error::new(
                "model_corrupt",
                format!("{}: the file ends before the model does", path.display()),
            ));
        }
        if ptr.is_null() {
            return Err(Error::new(
                "model_load_failed",
                format!("the engine could not load {}", path.display()),
            ));
        }
        let multilingual = unsafe { sys::whisper_is_multilingual(ptr) } != 0;
        Ok(Context { ptr, multilingual })
    }

    /// Language pre-detection over the first 30 s (ADR 0007): the language code and its probability.
    pub fn detect_language(
        &mut self,
        samples: &[f32],
        threads: i32,
    ) -> Result<(String, f32), Error> {
        let mut p = 0f32;
        let id = unsafe {
            sys::wsp_shim_detect_language(
                self.ptr,
                samples.as_ptr(),
                samples.len() as i32,
                threads,
                &mut p,
            )
        };
        if id < 0 {
            return Err(Error::new(
                "inference_failed",
                format!("language detection failed ({id})"),
            ));
        }
        let code = unsafe { CStr::from_ptr(sys::whisper_lang_str(id)) }
            .to_string_lossy()
            .into_owned();
        Ok((code, p))
    }

    /// The language the engine settled on in the last `full` call (for the plain-auto guard).
    pub fn full_language(&self) -> Option<String> {
        let id = unsafe { sys::whisper_full_lang_id(self.ptr) };
        (id >= 0).then(|| {
            unsafe { CStr::from_ptr(sys::whisper_lang_str(id)) }
                .to_string_lossy()
                .into_owned()
        })
    }

    /// One transcription under the Decoding profile; returns the engine's raw segments.
    pub fn full(
        &mut self,
        samples: &[f32],
        threads: i32,
        language: &str,
        prompt: Option<&str>,
    ) -> Result<Vec<RawSegment>, Error> {
        self.full_abortable(samples, threads, language, prompt, &mut || false)
    }

    /// As `full`, polling `poll` at the engine's checkpoints (on the calling thread). When
    /// it returns true the engine stops and this returns the `aborted` category; the caller
    /// knows whether that was a timeout. The poll never unwinds into the engine: a panic in
    /// it stops the run and comes back as `internal`.
    pub fn full_abortable(
        &mut self,
        samples: &[f32],
        threads: i32,
        language: &str,
        prompt: Option<&str>,
        poll: &mut dyn FnMut() -> bool,
    ) -> Result<Vec<RawSegment>, Error> {
        let lang = CString::new(language).expect("validated language code");
        let prompt = prompt.map(|p| CString::new(p).expect("validated prompt"));
        let mut tramp = Trampoline {
            poll,
            fired: false,
            panicked: false,
        };
        let rc = unsafe {
            sys::wsp_shim_full(
                self.ptr,
                samples.as_ptr(),
                samples.len() as i32,
                threads,
                lang.as_ptr(),
                prompt.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
                Some(trampoline),
                (&mut tramp as *mut Trampoline).cast(),
            )
        };
        if tramp.panicked {
            return Err(Error::new("internal", "the abort poll panicked"));
        }
        if tramp.fired {
            return Err(Error::new("aborted", "stopped at the engine's abort poll"));
        }
        if rc != 0 {
            return Err(Error::new(
                "inference_failed",
                format!("whisper_full returned {rc}"),
            ));
        }
        let n = unsafe { sys::whisper_full_n_segments(self.ptr) };
        Ok((0..n)
            .map(|i| unsafe {
                RawSegment {
                    start_cs: sys::whisper_full_get_segment_t0(self.ptr, i),
                    end_cs: sys::whisper_full_get_segment_t1(self.ptr, i),
                    text: CStr::from_ptr(sys::whisper_full_get_segment_text(self.ptr, i))
                        .to_bytes()
                        .to_vec(),
                }
            })
            .collect())
    }
}

struct Trampoline<'a> {
    poll: &'a mut dyn FnMut() -> bool,
    fired: bool,
    panicked: bool,
}

/// The engine's abort callback. A Rust panic must not unwind through C++ frames, so it is
/// caught here and turned into a stop.
unsafe extern "C" fn trampoline(user_data: *mut std::ffi::c_void) -> bool {
    let t = &mut *(user_data as *mut Trampoline);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (t.poll)())) {
        Ok(stop) => {
            t.fired |= stop;
            stop
        }
        Err(_) => {
            t.panicked = true;
            true
        }
    }
}

/// The engine's system-info line: which kernels this build runs (the "kernel path").
pub fn kernel_path() -> String {
    init();
    unsafe { CStr::from_ptr(sys::whisper_print_system_info()) }
        .to_string_lossy()
        .trim()
        .to_string()
}
