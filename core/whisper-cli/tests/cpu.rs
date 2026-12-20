//! Below the ISA baseline the process adapter answers `cpu_unsupported` before any ggml call
//! (ADR 0005). `SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES` stands in for a CPU that lacks the
//! features, so this checks the refusal path on any machine; CI additionally runs the same
//! binary under QEMU with a CPU model below the baseline.
#[path = "../../whisper-core/tests/support/mod.rs"]
mod support;

use serde_json::Value;
use std::process::{Command, Output};
use std::sync::OnceLock;
use support::*;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const BASELINE: (&str, &[&str]) = ("linux-x86_64-v3", &["avx", "avx2", "fma", "f16c", "bmi2"]);
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const BASELINE: (&str, &[&str]) = ("linux-arm64-v8.2", &["dotprod", "fp16"]);
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const BASELINE: (&str, &[&str]) = ("macos-arm64", &["dotprod", "fp16"]);

fn cli(args: &[&str], env: &[(&str, &str)]) -> Output {
    static BIN: OnceLock<std::path::PathBuf> = OnceLock::new();
    let bin =
        BIN.get_or_init(|| build_artifact("sussurrante-whisper-cli", "sussurrante-whisper", false));
    Command::new(bin)
        .env_remove("KMP_DUPLICATE_LIB_OK")
        .env_remove("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES")
        .envs(env.iter().copied())
        .args(args)
        .output()
        .unwrap()
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {:?}", o.stdout))
}

#[test]
fn info_reports_the_target_and_its_isa_features() {
    let o = cli(&["info"], &[]);
    assert!(o.status.success());
    let v = json(&o);
    assert_eq!(v["target"], BASELINE.0);
    assert_eq!(v["isa_features"], serde_json::json!(BASELINE.1));
    assert_eq!(v["missing_features"], serde_json::json!([]));
    assert!(v["kernel_path"].is_string());
}

#[test]
fn info_below_the_baseline_names_what_is_missing_and_calls_no_ggml() {
    let hidden = BASELINE.1[0];
    let o = cli(
        &["info"],
        &[("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES", hidden)],
    );
    assert!(o.status.success(), "info can't fail, and mustn't crash");
    let v = json(&o);
    assert_eq!(v["missing_features"], serde_json::json!([hidden]));
    // The kernel path comes from ggml, whose first call would be a SIGILL on such a CPU.
    assert!(v["kernel_path"].is_null());
}

#[test]
fn transcribe_below_the_baseline_is_a_cpu_unsupported_envelope_before_the_model_is_read() {
    let hidden = BASELINE.1.join(",");
    let o = cli(
        &[
            "transcribe",
            "--model",
            "/nonexistent.bin",
            "/nonexistent.wav",
        ],
        &[("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES", &hidden)],
    );
    assert_eq!(o.status.code(), Some(1));
    let v = json(&o);
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "cpu_unsupported");
    for f in BASELINE.1 {
        assert!(v["error"]["message"].as_str().unwrap().contains(f));
    }
}

#[test]
fn an_unknown_name_in_the_hide_list_is_an_error_not_a_silent_no_op() {
    let o = cli(
        &[
            "transcribe",
            "--model",
            "/nonexistent.bin",
            "/nonexistent.wav",
        ],
        &[("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES", "avx3")],
    );
    assert_eq!(o.status.code(), Some(1));
    let v = json(&o);
    assert_eq!(v["ok"], false);
    let m = v["error"]["message"].as_str().unwrap();
    assert!(
        m.contains("avx3") && m.contains("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES"),
        "{m}"
    );
}
