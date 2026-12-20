//! The CLI, and the three adapters side by side: the same transcription through the
//! library, the CLI process and the cdylib's C ABI, validated against the #30 schemas.
//!
//! "Byte-identical" here is the `result` (the Transcript) byte for byte, never
//! re-serialised, and the Diagnostics identical except the run-dependent keys
//! (`adapter`, `load_ms`, `decode_ms`, `inference_ms`, `core_ms`): timings and the adapter's
//! own name cannot be equal across runs, and the spec says they are never compared.
#[path = "../../whisper-core/tests/support/mod.rs"]
mod support;

use serde_json::Value;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::Instant;
use support::*;
use sussurrante_whisper_core::{Adapter, Call, Model};

/// Two statically linked copies of libomp in one process make the second abort with
/// `OMP: Error #15` (ADR 0004, known risk). This test process holds two on purpose: the
/// library (linked into it) and the cdylib it `dlopen`s. So this binary, and only this one,
/// sets `KMP_DUPLICATE_LIB_OK` before `main`, while it is still single-threaded (so `setenv`
/// is safe), and removes it from the environment of every process it starts. It never
/// reaches xtask, the PHP driver or any other test.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[used]
#[cfg_attr(target_os = "linux", link_section = ".init_array")]
#[cfg_attr(target_os = "macos", link_section = "__DATA,__mod_init_func")]
static ALLOW_TWO_LIBOMPS: extern "C" fn() = {
    extern "C" fn set() {
        extern "C" {
            fn setenv(name: *const std::ffi::c_char, value: *const std::ffi::c_char, o: i32)
                -> i32;
        }
        unsafe { setenv(c"KMP_DUPLICATE_LIB_OK".as_ptr(), c"TRUE".as_ptr(), 1) };
    }
    set
};

/// The cdylib's loaded-model counter is process-wide, so two tests holding a model in this
/// process would warn `multiple_loaded_models` into each other's Diagnostics: serialise them.
static ONE_MODEL_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_model_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_MODEL_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

const OPTIONS: &str = r#"{"threads":4}"#;

fn cli(args: &[&str]) -> Output {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    let bin =
        BIN.get_or_init(|| build_artifact("sussurrante-whisper-cli", "sussurrante-whisper", false));
    Command::new(bin)
        .env_remove("KMP_DUPLICATE_LIB_OK")
        .args(args)
        .output()
        .unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8(o.stdout.clone())
        .unwrap()
        .trim_end()
        .to_string()
}

#[test]
fn info_prints_the_core_info() {
    let o = cli(&["info"]);
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["engine_commit"], PINNED_ENGINE_COMMIT);
    assert_eq!(v["target"], sussurrante_whisper_core::TARGET);
}

#[test]
fn a_usage_error_exits_64_without_an_envelope() {
    for args in [
        &[][..],
        &["transcribe"],
        &["transcribe", "--model", "m"],
        &["bogus"],
        &["info", "extra"],
    ] {
        let o = cli(args);
        assert_eq!(o.status.code(), Some(64), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_missing_model_is_a_failure_envelope_and_exit_1() {
    let o = cli(&[
        "transcribe",
        "--model",
        "/nonexistent/ggml-base.bin",
        "/nonexistent.wav",
    ]);
    assert_eq!(o.status.code(), Some(1));
    let env = stdout(&o);
    validate("envelope", &env);
    assert_eq!(
        serde_json::from_str::<Value>(&env).unwrap()["error"]["code"],
        "model_missing"
    );
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn transcribes_the_fixture_into_a_schema_valid_envelope() {
    let (model, wav) = (base_model(), jfk_wav());
    let o = cli(&[
        "transcribe",
        "--model",
        model.to_str().unwrap(),
        "--options",
        OPTIONS,
        wav.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let env = stdout(&o);
    validate("envelope", &env);
    let diag = split(&env).diag;
    assert_eq!(diag["adapter"], "process");
    assert!(diag["load_ms"].is_u64());
    assert!(diag["core_ms"].as_u64() >= diag["inference_ms"].as_u64());
}

// ---- the cdylib, loaded the way an FFI host loads it ----

struct Cdylib(libloading::Library);

impl Cdylib {
    fn open() -> Cdylib {
        Cdylib(unsafe {
            libloading::Library::new(build_artifact(
                "sussurrante-whisper-cdylib",
                "sussurrante_whisper",
                true,
            ))
            .unwrap()
        })
    }

    fn take(&self, p: *mut c_char) -> String {
        assert!(!p.is_null());
        let s = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
        unsafe {
            (self
                .0
                .get::<unsafe extern "C" fn(*mut c_char)>(b"wsp_string_free")
                .unwrap())(p)
        };
        s
    }

    fn info(&self) -> String {
        self.take(unsafe {
            (self
                .0
                .get::<unsafe extern "C" fn() -> *mut c_char>(b"wsp_info")
                .unwrap())()
        })
    }

    /// Load, transcribe once, free: Ok(envelope) or Err(failure envelope of the load).
    fn transcribe(&self, model: &Path, wav: &Path, options: &str) -> Result<String, String> {
        type Load = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_void;
        type Run = unsafe extern "C" fn(*const c_void, *const c_char, *const c_char) -> *mut c_char;
        let c = |p: &str| CString::new(p).unwrap();
        unsafe {
            let mut err: *mut c_char = std::ptr::null_mut();
            let handle = (self.0.get::<Load>(b"wsp_model_load").unwrap())(
                c(model.to_str().unwrap()).as_ptr(),
                &mut err,
            );
            if handle.is_null() {
                return Err(self.take(err));
            }
            let out = (self.0.get::<Run>(b"wsp_transcribe_file").unwrap())(
                handle,
                c(wav.to_str().unwrap()).as_ptr(),
                c(options).as_ptr(),
            );
            let env = self.take(out);
            (self
                .0
                .get::<unsafe extern "C" fn(*mut c_void)>(b"wsp_model_free")
                .unwrap())(handle);
            Ok(env)
        }
    }
}

/// The abort callback records which thread it ran on (ADR 0004: only the calling one) and
/// declines to stop.
extern "C" fn record_thread(user_data: *mut c_void) -> std::ffi::c_int {
    let seen = unsafe { &*(user_data as *const std::sync::Mutex<Vec<std::thread::ThreadId>>) };
    seen.lock().unwrap().push(std::thread::current().id());
    0
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn the_cdylibs_abort_callback_fires_only_on_the_calling_thread() {
    let _one = one_model_at_a_time();
    let lib = Cdylib::open();
    type Load = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_void;
    type Run = unsafe extern "C" fn(
        *const c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        extern "C" fn(*mut c_void) -> std::ffi::c_int,
        *mut c_void,
    ) -> *mut c_char;
    let seen: std::sync::Mutex<Vec<std::thread::ThreadId>> = std::sync::Mutex::new(Vec::new());
    let (model, wav) = (base_model(), jfk_wav());
    let c = |p: &str| CString::new(p).unwrap();
    let envelope = unsafe {
        let mut err: *mut c_char = std::ptr::null_mut();
        let handle = (lib.0.get::<Load>(b"wsp_model_load").unwrap())(
            c(model.to_str().unwrap()).as_ptr(),
            &mut err,
        );
        assert!(!handle.is_null());
        let out = (lib.0.get::<Run>(b"wsp_transcribe_file_run").unwrap())(
            handle,
            c(wav.to_str().unwrap()).as_ptr(),
            c(r#"{"threads":4}"#).as_ptr(),
            c("{}").as_ptr(),
            record_thread,
            &seen as *const _ as *mut c_void,
        );
        let env = lib.take(out);
        (lib.0
            .get::<unsafe extern "C" fn(*mut c_void)>(b"wsp_model_free")
            .unwrap())(handle);
        env
    };
    assert!(envelope.starts_with(r#"{"ok":true"#), "{envelope}");
    let seen = seen.into_inner().unwrap();
    assert!(seen.len() > 10, "the engine polls often: {}", seen.len());
    assert!(
        seen.iter().all(|t| *t == std::thread::current().id()),
        "the callback ran on another thread"
    );
}

#[test]
fn the_cdylib_reports_the_same_info_as_the_cli() {
    let lib = Cdylib::open();
    assert_eq!(lib.info(), stdout(&cli(&["info"])));
}

#[test]
fn the_cdylib_load_failure_is_a_failure_envelope() {
    let lib = Cdylib::open();
    let env = lib
        .transcribe(
            Path::new("/nonexistent/ggml-base.bin"),
            Path::new("/x.wav"),
            "{}",
        )
        .unwrap_err();
    validate("envelope", &env);
    assert_eq!(
        serde_json::from_str::<Value>(&env).unwrap()["error"]["code"],
        "model_missing"
    );
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn library_cli_and_cdylib_give_byte_identical_results() {
    let _one = one_model_at_a_time();
    let (model_path, wav) = (base_model(), jfk_wav());

    let library = {
        let started = Instant::now();
        Model::load(&model_path).unwrap().transcribe_file(
            &wav,
            OPTIONS,
            Call {
                adapter: Adapter::Library,
                started,
                load_ms: None,
            },
        )
    };
    let process = stdout(&cli(&[
        "transcribe",
        "--model",
        model_path.to_str().unwrap(),
        "--options",
        OPTIONS,
        wav.to_str().unwrap(),
    ]));
    let ffi = Cdylib::open()
        .transcribe(&model_path, &wav, OPTIONS)
        .unwrap();

    for env in [&library, &process, &ffi] {
        validate("envelope", env);
    }
    let (l, p, f) = (split(&library), split(&process), split(&ffi));
    assert_eq!(l.result, p.result, "library vs CLI");
    assert_eq!(l.result, f.result, "library vs cdylib");
    assert_eq!(stable_diag(&l.diag), stable_diag(&p.diag));
    assert_eq!(stable_diag(&l.diag), stable_diag(&f.diag));
    let order = |e: &str| diag_key_order(e);
    assert_eq!(order(&library), order(&process));
    assert_eq!(order(&library), order(&ffi));
    assert_eq!(
        (
            l.diag["adapter"].as_str(),
            p.diag["adapter"].as_str(),
            f.diag["adapter"].as_str()
        ),
        (Some("library"), Some("process"), Some("ffi"))
    );
    // The envelope as a whole differs only in the run-dependent diagnostics: same prefix.
    let prefix = |e: &str| e[..e.find(r#","diag":"#).unwrap()].to_string();
    assert_eq!(prefix(&library), prefix(&process));
    assert_eq!(prefix(&library), prefix(&ffi));
}

#[test]
fn a_closed_stdout_is_not_a_panic() {
    let bin = build_artifact("sussurrante-whisper-cli", "sussurrante-whisper", false);
    let o = Command::new("sh")
        .env_remove("KMP_DUPLICATE_LIB_OK")
        .arg("-c")
        .arg(format!("{} info >&-", bin.display()))
        .output()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&o.stderr).contains("panicked"),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

// ---- run parameters: the timeout and the abort hook ----

/// 5 s of 16 kHz mono silence: reaches the engine, short to run.
fn silence_wav(name: &str) -> PathBuf {
    let n = 16000u32 * 5;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + n * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]);
    b.extend(16000u32.to_le_bytes());
    b.extend(32000u32.to_le_bytes());
    b.extend([2, 0, 16, 0]);
    b.extend(b"data");
    b.extend((n * 2).to_le_bytes());
    b.extend(vec![0u8; (n * 2) as usize]);
    let p = std::env::temp_dir().join(format!("{name}-{}.wav", std::process::id()));
    std::fs::write(&p, b).unwrap();
    p
}

fn error_code(env: &str) -> String {
    validate("envelope", env);
    let v: Value = serde_json::from_str(env).unwrap();
    assert_eq!(v["ok"], false, "{env}");
    v["error"]["code"].as_str().unwrap().to_string()
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_cli_takes_run_parameters_and_a_timeout_is_a_failure_envelope() {
    let (model, wav) = (base_model(), silence_wav("cli-timeout"));
    let o = cli(&[
        "transcribe",
        "--model",
        model.to_str().unwrap(),
        "--options",
        r#"{"threads":2}"#,
        "--run",
        r#"{"timeout_ms":1}"#,
        wav.to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(error_code(&stdout(&o)), "timeout");
}

/// The 4th poll stops: the first two are the core's own, so the stop lands in the engine.
const STOP_AT: u32 = 4;

extern "C" fn stop_now(user_data: *mut c_void) -> i32 {
    // user_data is a (thread id, poll count, polled off-thread) the test owns.
    let state = unsafe { &mut *(user_data as *mut (std::thread::ThreadId, u32, bool)) };
    state.1 += 1;
    state.2 |= std::thread::current().id() != state.0;
    (state.1 >= STOP_AT) as i32
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_cdylib_takes_run_parameters_and_an_abort_callback() {
    let _one = one_model_at_a_time();
    let lib = Cdylib::open();
    let (model_path, wav) = (base_model(), silence_wav("ffi-run"));
    type Run = unsafe extern "C" fn(
        *const c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        Option<extern "C" fn(*mut c_void) -> i32>,
        *mut c_void,
    ) -> *mut c_char;
    type Load = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_void;
    let c = |p: &str| CString::new(p).unwrap();
    unsafe {
        let handle = (lib.0.get::<Load>(b"wsp_model_load").unwrap())(
            c(model_path.to_str().unwrap()).as_ptr(),
            std::ptr::null_mut(),
        );
        assert!(!handle.is_null());
        let run = lib.0.get::<Run>(b"wsp_transcribe_file_run").unwrap();
        let path = c(wav.to_str().unwrap());
        let opts = c(r#"{"threads":2,"language":"en"}"#);

        // The timeout travels as JSON.
        let env = lib.take(run(
            handle,
            path.as_ptr(),
            opts.as_ptr(),
            c(r#"{"timeout_ms":1}"#).as_ptr(),
            None,
            std::ptr::null_mut(),
        ));
        assert_eq!(error_code(&env), "timeout");

        // The abort callback is polled on the calling thread and ends the run.
        let mut state = (std::thread::current().id(), 0u32, false);
        let env = lib.take(run(
            handle,
            path.as_ptr(),
            opts.as_ptr(),
            c("{}").as_ptr(),
            Some(stop_now),
            (&mut state as *mut (std::thread::ThreadId, u32, bool)).cast(),
        ));
        assert_eq!(error_code(&env), "aborted");
        assert_eq!(state.1, STOP_AT, "{state:?}");
        assert!(!state.2, "polled off the calling thread: {state:?}");

        // Bad run parameters are invalid_options; NULL run and callback mean none.
        let env = lib.take(run(
            handle,
            path.as_ptr(),
            opts.as_ptr(),
            c(r#"{"timeout_ms":0}"#).as_ptr(),
            None,
            std::ptr::null_mut(),
        ));
        assert_eq!(error_code(&env), "invalid_options");
        let env = lib.take(run(
            handle,
            path.as_ptr(),
            opts.as_ptr(),
            std::ptr::null(),
            None,
            std::ptr::null_mut(),
        ));
        assert_eq!(serde_json::from_str::<Value>(&env).unwrap()["ok"], true);
        (lib.0
            .get::<unsafe extern "C" fn(*mut c_void)>(b"wsp_model_free")
            .unwrap())(handle);
    }
}

// ---- audio inputs and the External decoder (#35) ----

fn junk() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/conformance/fixtures/junk.bin")
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_cli_takes_the_external_decoder_run_parameter() {
    let _one = one_model_at_a_time();
    let model = base_model();
    let run = |run: &str| -> String {
        let o = cli(&[
            "transcribe",
            "--model",
            model.to_str().unwrap(),
            "--run",
            run,
            junk().to_str().unwrap(),
        ]);
        error_code(&stdout(&o))
    };
    assert_eq!(run(r#"{"external_decoder":false}"#), "audio_unsupported");
    assert_eq!(
        run(r#"{"external_decoder":"/nonexistent/ffmpeg"}"#),
        "decoder_failed"
    );
    assert_eq!(run(r#"{"external_decoder":true}"#), "invalid_options");
}

/// The data chunk of a 16 kHz mono s16 WAV as f32 (s16 / 32768).
fn decode_wav(b: &[u8]) -> Vec<f32> {
    let mut at = 12;
    while &b[at..at + 4] != b"data" {
        at += 8 + u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
    }
    let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
    b[at + 8..at + 8 + len]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.0)
        .collect()
}

#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn the_cdylib_takes_buffers_and_samples_with_run_parameters_and_abort() {
    type File = unsafe extern "C" fn(
        *const c_void,
        *const c_char,
        *const c_char,
        *const c_char,
        Option<extern "C" fn(*mut c_void) -> i32>,
        *mut c_void,
    ) -> *mut c_char;
    type Buffer = unsafe extern "C" fn(
        *const c_void,
        *const u8,
        usize,
        *const c_char,
        *const c_char,
        Option<extern "C" fn(*mut c_void) -> i32>,
        *mut c_void,
    ) -> *mut c_char;
    type Samples = unsafe extern "C" fn(
        *const c_void,
        *const f32,
        usize,
        *const c_char,
        *const c_char,
        Option<extern "C" fn(*mut c_void) -> i32>,
        *mut c_void,
    ) -> *mut c_char;
    type Load = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_void;
    let _one = one_model_at_a_time();
    let (model, wav) = (base_model(), jfk_wav());
    let bytes = std::fs::read(&wav).unwrap();
    let f32s = decode_wav(&bytes);
    let lib = Cdylib::open();
    let c = |p: &str| CString::new(p).unwrap();
    let (opts, off) = (c(OPTIONS), c(r#"{"external_decoder":false}"#));
    let path = c(wav.to_str().unwrap());
    unsafe {
        let h = (lib.0.get::<Load>(b"wsp_model_load").unwrap())(
            c(model.to_str().unwrap()).as_ptr(),
            std::ptr::null_mut(),
        );
        assert!(!h.is_null());
        let null = std::ptr::null_mut();
        let file = lib.take((lib.0.get::<File>(b"wsp_transcribe_file_run").unwrap())(
            h,
            path.as_ptr(),
            opts.as_ptr(),
            off.as_ptr(),
            None,
            null,
        ));
        let buffer = lib.take((lib.0.get::<Buffer>(b"wsp_transcribe_buffer").unwrap())(
            h,
            bytes.as_ptr(),
            bytes.len(),
            opts.as_ptr(),
            off.as_ptr(),
            None,
            null,
        ));
        let samples = lib.take((lib.0.get::<Samples>(b"wsp_transcribe_samples").unwrap())(
            h,
            f32s.as_ptr(),
            f32s.len(),
            opts.as_ptr(),
            std::ptr::null(),
            None,
            null,
        ));
        for env in [&file, &buffer, &samples] {
            validate("envelope", env);
        }
        assert_eq!(split(&file).result, split(&buffer).result);
        assert_eq!(split(&file).result, split(&samples).result);
        assert_eq!(split(&samples).diag["decoder"], "samples");
        // The abort callback reaches the buffer and samples inputs too.
        let mut state = (std::thread::current().id(), 0u32, false);
        let data = (&mut state as *mut (std::thread::ThreadId, u32, bool)).cast();
        let env = lib.take((lib.0.get::<Buffer>(b"wsp_transcribe_buffer").unwrap())(
            h,
            bytes.as_ptr(),
            bytes.len(),
            opts.as_ptr(),
            off.as_ptr(),
            Some(stop_now),
            data,
        ));
        assert_eq!(error_code(&env), "aborted");
        (lib.0
            .get::<unsafe extern "C" fn(*mut c_void)>(b"wsp_model_free")
            .unwrap())(h);
    }
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_c_abi_guards_buffer_and_sample_lengths() {
    type Buffer = unsafe extern "C" fn(
        *const c_void,
        *const u8,
        usize,
        *const c_char,
        *const c_char,
        Option<extern "C" fn(*mut c_void) -> i32>,
        *mut c_void,
    ) -> *mut c_char;
    type Samples = unsafe extern "C" fn(
        *const c_void,
        *const f32,
        usize,
        *const c_char,
        *const c_char,
        Option<extern "C" fn(*mut c_void) -> i32>,
        *mut c_void,
    ) -> *mut c_char;
    type Load = unsafe extern "C" fn(*const c_char, *mut *mut c_char) -> *mut c_void;
    let _one = one_model_at_a_time();
    let lib = Cdylib::open();
    let model = base_model();
    let opts = CString::new(OPTIONS).unwrap();
    unsafe {
        let h = (lib.0.get::<Load>(b"wsp_model_load").unwrap())(
            CString::new(model.to_str().unwrap()).unwrap().as_ptr(),
            std::ptr::null_mut(),
        );
        assert!(!h.is_null());
        let buffer = lib.0.get::<Buffer>(b"wsp_transcribe_buffer").unwrap();
        let samples = lib.0.get::<Samples>(b"wsp_transcribe_samples").unwrap();
        let null = std::ptr::null_mut();
        let dangling = 8usize;
        let off = CString::new(r#"{"external_decoder":false}"#).unwrap();
        let b = |p: *const u8, n: usize| {
            lib.take(buffer(h, p, n, opts.as_ptr(), off.as_ptr(), None, null))
        };
        let s = |p: *const f32, n: usize| {
            lib.take(samples(
                h,
                p,
                n,
                opts.as_ptr(),
                std::ptr::null(),
                None,
                null,
            ))
        };
        // NULL with length 0 is empty audio; the buffer then is not a recognised format.
        assert_eq!(error_code(&b(std::ptr::null(), 0)), "audio_unsupported");
        let empty = s(std::ptr::null(), 0);
        validate("envelope", &empty);
        let result: Value = serde_json::from_str(&split(&empty).result).unwrap();
        assert_eq!(result["duration_ms"], 0);
        // NULL with a length is a caller bug, answered with an envelope, not a crash.
        assert_eq!(error_code(&b(std::ptr::null(), 10)), "internal");
        assert_eq!(error_code(&s(std::ptr::null(), 10)), "internal");
        // A length no slice can have, or more samples than the engine can index, is refused
        // without reading the memory.
        assert_eq!(
            error_code(&b(dangling as *const u8, usize::MAX)),
            "audio_unsupported"
        );
        assert_eq!(
            error_code(&s(dangling as *const f32, usize::MAX / 2)),
            "audio_unsupported"
        );
        assert_eq!(
            error_code(&s(dangling as *const f32, i32::MAX as usize + 1)),
            "audio_unsupported"
        );
        (lib.0
            .get::<unsafe extern "C" fn(*mut c_void)>(b"wsp_model_free")
            .unwrap())(h);
    }
}
