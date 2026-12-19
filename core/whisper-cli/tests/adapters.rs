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

const OPTIONS: &str = r#"{"threads":4}"#;

/// Build a workspace package and return the artifact cargo reports for `target`: the
/// executable, or with `shared` the shared library. (`CARGO_BIN_EXE_*` is not set for this
/// package's tests on the toolchain in use, and the cdylib has no such variable anyway.)
fn build_artifact(package: &str, target: &str, shared: bool) -> PathBuf {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.args(["build", "--locked", "-p", package, "--message-format=json"]);
    if !cfg!(debug_assertions) {
        cmd.arg("--release");
    }
    let o = cmd.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|m| m["reason"] == "compiler-artifact" && m["target"]["name"] == target)
        .find_map(|m| {
            if shared {
                m["filenames"]
                    .as_array()?
                    .iter()
                    .filter_map(|f| f.as_str())
                    .find(|f| f.ends_with(".so"))
                    .map(PathBuf::from)
            } else {
                m["executable"].as_str().map(PathBuf::from)
            }
        })
        .unwrap_or_else(|| panic!("cargo reported no artifact for {target}"))
}

fn cli(args: &[&str]) -> Output {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    let bin =
        BIN.get_or_init(|| build_artifact("sussurrante-whisper-cli", "sussurrante-whisper", false));
    Command::new(bin).args(args).output().unwrap()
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
    assert_eq!(v["target"], "linux-x86_64-v3");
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
    let (model_path, wav) = (base_model(), jfk_wav());

    let library = {
        let started = Instant::now();
        Model::load(&model_path).unwrap().transcribe_file(
            &wav,
            OPTIONS,
            Call {
                adapter: Adapter::Library,
                started,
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
