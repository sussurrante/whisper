//! The core reference driver, observed through its binary.
//! Model-backed tests are `#[ignore]`d; CI runs them with `--include-ignored`.
use std::fs;

/// The target the tests run on (ADR 0005), written out per platform.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const TARGET_ID: &str = "linux-x86_64-v3";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const TARGET_ID: &str = "linux-arm64-v8.2";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const TARGET_ID: &str = "macos-arm64";
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn driver(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_reference_driver"))
        .args(args)
        .output()
        .unwrap()
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

/// A scratch spec tree: two golden cases and one error case over the committed fixtures.
fn scratch() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let cases = d.path().join("cases/engine");
    fs::create_dir_all(&cases).unwrap();
    let case = |id: &str, fixture: &str, options: &str, expect: &str| {
        fs::write(
            cases.join(format!("{id}.json")),
            format!(
                r#"{{"id":"{id}","spec":"x","since":"1.0","input":{{"kind":"file","fixture":"{fixture}"}},"options":{options},"expect":{expect}}}"#
            ),
        )
        .unwrap();
    };
    case(
        "short",
        "short_50ms.wav",
        r#"{"model":"base","threads":2}"#,
        r#"{"golden":true}"#,
    );
    case(
        "empty",
        "zero_length.wav",
        r#"{"model":"base","threads":2}"#,
        r#"{"golden":true}"#,
    );
    case(
        "bad_threads",
        "short_50ms.wav",
        r#"{"model":"base","threads":0}"#,
        r#"{"error":"invalid_options"}"#,
    );
    d
}

fn args<'a>(d: &'a Path, extra: &[&'a str], out: &'a str) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "--cases".into(),
        d.join("cases").display().to_string(),
        "--fixtures".into(),
        repo()
            .join("spec/conformance/fixtures")
            .display()
            .to_string(),
        "--registry".into(),
        repo().join("spec/registry.json").display().to_string(),
        "--goldens-root".into(),
        d.join("goldens").display().to_string(),
        "--out".into(),
        d.join(out).display().to_string(),
    ];
    v.extend(extra.iter().map(|s| s.to_string()));
    v
}

fn run(d: &Path, extra: &[&str], out: &str) -> Output {
    let a = args(d, extra, out);
    driver(&a.iter().map(String::as_str).collect::<Vec<_>>())
}

fn goldens_dir(d: &Path) -> PathBuf {
    let o = run(d, &["--print-goldens-dir"], "unused.jsonl");
    PathBuf::from(text(&o).trim())
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn the_goldens_directory_is_keyed_by_core_version_and_target() {
    let d = scratch();
    let dir = goldens_dir(d.path());
    assert!(
        dir.ends_with(format!("goldens/0.0.0/{}", TARGET_ID)),
        "{}",
        dir.display()
    );
}

#[test]
fn bless_refuses_a_released_core_versions_goldens() {
    let d = scratch();
    let dir = goldens_dir(d.path());
    fs::create_dir_all(&dir).unwrap();
    let h = "a".repeat(64);
    fs::write(
        dir.join("MANIFEST.json"),
        format!(
            r#"{{"core_version":"0.0.0","engine_commit":"{}","target":"{TARGET_ID}","released":true,"models":{{}},"fixtures":{{}},"goldens":{{"short":"{h}"}}}}"#,
            "0".repeat(40)
        ),
    )
    .unwrap();
    fs::write(dir.join("short.json"), "keep").unwrap();
    let o = run(d.path(), &["--bless"], "out.jsonl");
    assert!(!o.status.success());
    assert!(text(&o).contains("released"), "{}", text(&o));
    assert_eq!(fs::read(dir.join("short.json")).unwrap(), b"keep");
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn blessing_twice_regenerates_identical_goldens() {
    let d = scratch();
    let o = run(d.path(), &["--bless"], "one.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let dir = goldens_dir(d.path());
    let first = snapshot(&dir);
    let names: Vec<&str> = first.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["MANIFEST.json", "empty.json", "short.json"]);
    let o = run(d.path(), &["--bless"], "two.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(snapshot(&dir), first);
    // A golden is the Transcript only, and holds no Diagnostics.
    let short = String::from_utf8(first[2].1.clone()).unwrap();
    assert!(
        short.starts_with(r#"{"text":"#) && !short.contains("diag"),
        "{short}"
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_driver_output_is_one_line_per_case_and_never_judged() {
    let d = scratch();
    let o = run(d.path(), &[], "out.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let out = fs::read_to_string(d.path().join("out.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = out
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let ids: Vec<&str> = lines.iter().map(|l| l["case"].as_str().unwrap()).collect();
    assert_eq!(ids, ["bad_threads", "empty", "short"]);
    assert_eq!(lines[0]["package"], "core");
    assert_eq!(lines[0]["adapter"], "library");
    assert_eq!(lines[0]["envelope"]["error"]["code"], "invalid_options");
    assert_eq!(lines[2]["envelope"]["ok"], true);
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_case_the_driver_cannot_run_yet_is_a_loud_failure_not_a_skip() {
    let d = scratch();
    fs::write(
        d.path().join("cases/engine/core_install.json"),
        r#"{"id":"core_install","spec":"x","since":"1.0","input":{"kind":"file","fixture":"short_50ms.wav"},"options":{"model":"base","threads":2},"requires":["surface:core_install"],"expect":{"error":"invalid_options"}}"#,
    )
    .unwrap();
    let o = run(d.path(), &[], "out.jsonl");
    assert!(!o.status.success());
    assert!(text(&o).contains("surface:core_install"), "{}", text(&o));
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn run_timeout_ms_and_the_abort_hook_reach_the_core() {
    let d = scratch();
    let write = |id: &str, extra: &str, expect: &str| {
        fs::write(
            d.path().join(format!("cases/engine/{id}.json")),
            format!(
                r#"{{"id":"{id}","spec":"x","since":"1.0","input":{{"kind":"file","fixture":"silence_5s.wav"}},"options":{{"model":"base","threads":2}}{extra},"expect":{expect}}}"#
            ),
        )
        .unwrap();
    };
    write(
        "timed_out",
        r#","run":{"timeout_ms":1}"#,
        r#"{"error":"timeout"}"#,
    );
    write(
        "stopped",
        r#","requires":["surface:abort"]"#,
        r#"{"error":"aborted"}"#,
    );
    // The hook is installed only for a case that expects `aborted`: this one must succeed.
    write("untouched", "", r#"{"golden":true}"#);
    let o = run(d.path(), &[], "out.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let out = fs::read_to_string(d.path().join("out.jsonl")).unwrap();
    let line = |id: &str| -> serde_json::Value {
        out.lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .find(|l| l["case"] == id)
            .unwrap()
    };
    assert_eq!(line("timed_out")["envelope"]["error"]["code"], "timeout");
    assert_eq!(line("stopped")["envelope"]["error"]["code"], "aborted");
    assert_eq!(line("untouched")["envelope"]["ok"], true);
}

#[test]
fn bless_refuses_an_existing_goldens_dir_whose_manifest_is_missing_or_unparseable() {
    for manifest in [None, Some("{not json")] {
        let d = scratch();
        let dir = goldens_dir(d.path());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("short.json"), "keep").unwrap();
        if let Some(m) = manifest {
            fs::write(dir.join("MANIFEST.json"), m).unwrap();
        }
        for flag in ["--bless", "--seal", "--check"] {
            let o = run(d.path(), &[flag], "out.jsonl");
            assert!(!o.status.success(), "{flag} with manifest {manifest:?}");
            assert!(text(&o).contains("MANIFEST.json"), "{}", text(&o));
        }
        assert_eq!(fs::read(dir.join("short.json")).unwrap(), b"keep");
    }
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_manifest_records_each_goldens_hash_and_the_loaded_models_real_hash() {
    let d = scratch();
    assert!(run(d.path(), &["--bless"], "out.jsonl").status.success());
    let dir = goldens_dir(d.path());
    let m: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("MANIFEST.json")).unwrap()).unwrap();
    assert_eq!(m["released"], false);
    for id in ["short", "empty"] {
        let bytes = fs::read(dir.join(format!("{id}.json"))).unwrap();
        assert_eq!(m["goldens"][id], sha(&bytes).as_str(), "{id}");
    }
    assert_eq!(m["goldens"].as_object().unwrap().len(), 2);
    let model = std::env::var_os("SUSSURRANTE_WHISPER_CACHE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap()).join(".cache/sussurrante-whisper")
        })
        .join("models/ggml-base.bin");
    assert_eq!(m["models"]["base"], sha(&fs::read(model).unwrap()).as_str());
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn a_model_whose_bytes_differ_from_the_registry_is_a_failure() {
    let d = scratch();
    let mut registry: serde_json::Value =
        serde_json::from_slice(&fs::read(repo().join("spec/registry.json")).unwrap()).unwrap();
    for m in registry["models"].as_array_mut().unwrap() {
        if m["id"] == "base" {
            m["sha256"] = "0".repeat(64).into();
        }
    }
    let reg = d.path().join("registry.json");
    fs::write(&reg, registry.to_string()).unwrap();
    let o = run(
        d.path(),
        &["--bless", "--registry", reg.to_str().unwrap()],
        "out.jsonl",
    );
    assert!(!o.status.success());
    assert!(
        text(&o).contains("sha256") || text(&o).contains("SHA-256"),
        "{}",
        text(&o)
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn check_regenerates_without_writing_and_works_on_a_sealed_version() {
    let d = scratch();
    assert!(run(d.path(), &["--bless"], "out.jsonl").status.success());
    let dir = goldens_dir(d.path());
    let before = snapshot(&dir);
    let o = run(d.path(), &["--check"], "check.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(snapshot(&dir), before, "--check must not write");
    // Sealed: the manifest says released, and the goldens must still be reproduced.
    assert!(run(d.path(), &["--seal"], "out.jsonl").status.success());
    let sealed = snapshot(&dir);
    let o = run(d.path(), &["--check"], "check.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(snapshot(&dir), sealed);
    // A tampered golden fails the check, and the message names it.
    fs::write(dir.join("short.json"), "{\"text\":\"x\"}\n").unwrap();
    let o = run(d.path(), &["--check"], "check.jsonl");
    assert!(!o.status.success());
    assert!(text(&o).contains("short.json"), "{}", text(&o));
    // So does a golden that is missing.
    fs::remove_file(dir.join("empty.json")).unwrap();
    assert!(text(&run(d.path(), &["--check"], "check.jsonl")).contains("empty.json"));
}

// ---- the samples surface, buffers and the external decoder (#35) ----

fn add_case(d: &Path, group: &str, json: &str) {
    let dir = d.join("cases").join(group);
    fs::create_dir_all(&dir).unwrap();
    let id = serde_json::from_str::<serde_json::Value>(json).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    fs::write(dir.join(format!("{id}.json")), json).unwrap();
}

fn lines(d: &Path, out: &str) -> Vec<serde_json::Value> {
    fs::read_to_string(d.join(out))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn line<'a>(all: &'a [serde_json::Value], id: &str) -> &'a serde_json::Value {
    all.iter()
        .find(|l| l["case"] == id)
        .unwrap_or_else(|| panic!("no line for {id}"))
}

fn ffmpeg_installed() -> bool {
    let found = Command::new("ffmpeg").arg("-version").output().is_ok();
    assert!(
        found || std::env::var_os("CI").is_none(),
        "CI installs ffmpeg"
    );
    found
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn samples_and_buffer_cases_run_and_match_their_file_sibling() {
    let d = scratch();
    let case = |id: &str, kind: &str, requires: &str| {
        format!(
            r#"{{"id":"{id}","spec":"x","since":"1.0","input":{{"kind":"{kind}","fixture":"short_50ms.wav"}},"options":{{"model":"base","threads":2}},"requires":[{requires}],"expect":{{"like":"short","class":"exact"}}}}"#
        )
    };
    add_case(
        d.path(),
        "decoding",
        &case("short_samples", "samples", r#""surface:samples""#),
    );
    add_case(d.path(), "decoding", &case("short_buffer", "buffer", ""));
    let o = run(d.path(), &[], "out.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let all = lines(d.path(), "out.jsonl");
    let result = |id: &str| line(&all, id)["envelope"]["result"].to_string();
    assert_eq!(result("short_samples"), result("short"));
    assert_eq!(result("short_buffer"), result("short"));
    assert_eq!(
        line(&all, "short_samples")["envelope"]["diag"]["decoder"],
        "samples"
    );
    assert_eq!(
        line(&all, "short_buffer")["envelope"]["diag"]["decoder"],
        "wav"
    );
}

#[test]
#[ignore = "needs the base model: cargo xtask core fetch"]
fn the_external_decoder_environment_is_the_cases_to_ask_for() {
    let d = scratch();
    let case = |id: &str, fixture: &str, run: &str, requires: &str, expect: &str| {
        add_case(
            d.path(),
            "errors",
            &format!(
                r#"{{"id":"{id}","spec":"x","since":"1.0","input":{{"kind":"file","fixture":"{fixture}"}},"options":{{"model":"base","threads":2}},"run":{run},"requires":[{requires}],"expect":{expect}}}"#
            ),
        )
    };
    // `no_external_decoder` holds by construction, even where ffmpeg is installed.
    case(
        "no_ext",
        "junk.bin",
        "{}",
        r#""no_external_decoder""#,
        r#"{"error":"audio_unsupported"}"#,
    );
    // The run parameter reaches the core.
    case(
        "bad_ext",
        "junk.bin",
        r#"{"external_decoder":"/nonexistent/ffmpeg"}"#,
        "",
        r#"{"error":"decoder_failed"}"#,
    );
    case(
        "ext_fails",
        "junk.bin",
        "{}",
        r#""external_decoder""#,
        r#"{"error":"decoder_failed"}"#,
    );
    case(
        "ext_m4a",
        "tone_44k_stereo.m4a",
        "{}",
        r#""external_decoder""#,
        r#"{"golden":false}"#.replace("false", "true").as_str(),
    );
    let o = run(d.path(), &[], "out.jsonl");
    // ext_m4a has a golden expectation only so the case is valid JSON: no --bless is run.
    assert!(o.status.success(), "{}", text(&o));
    let all = lines(d.path(), "out.jsonl");
    let code = |id: &str| line(&all, id)["envelope"]["error"]["code"].clone();
    assert_eq!(code("no_ext"), "audio_unsupported");
    assert_eq!(code("bad_ext"), "decoder_failed");
    if ffmpeg_installed() {
        assert_eq!(code("ext_fails"), "decoder_failed");
        assert_eq!(
            line(&all, "ext_m4a")["envelope"]["diag"]["decoder"],
            "external"
        );
    } else {
        for id in ["ext_fails", "ext_m4a"] {
            assert_eq!(line(&all, id)["skipped"], "environment", "{id}");
        }
    }
}

// ---- model-management cases (#43) ----

#[test]
fn a_model_management_case_is_an_environment_skip_for_the_core_driver_not_a_failure() {
    // The library adapter has no fake mirror, and model management is a language package's
    // (the Native core has none): a case of another op that requires `network:mirror` is the
    // same reported skip as any unmet environment tag. One that doesn't is still loud.
    let d = tempfile::tempdir().unwrap();
    add_case(
        d.path(),
        "models",
        r#"{"id":"dl","spec":"x","since":"1.0","op":"download","options":{"model":"tiny"},"requires":["network:mirror"],"expect":{"ok":true}}"#,
    );
    let o = run(d.path(), &[], "out.jsonl");
    assert!(o.status.success(), "{}", text(&o));
    let all = lines(d.path(), "out.jsonl");
    assert_eq!(line(&all, "dl")["skipped"], "environment");
    assert!(line(&all, "dl").get("envelope").is_none());

    add_case(
        d.path(),
        "models",
        r#"{"id":"bare","spec":"x","since":"1.0","op":"list","expect":{"ok":true}}"#,
    );
    let o = run(d.path(), &[], "out2.jsonl");
    assert!(!o.status.success());
    assert!(text(&o).contains("op 'list'"), "{}", text(&o));
}

/// The host's OpenMP thread caps must not reach a conformance run: with the team capped, the
/// engine's output moves (and the driver would report a confusing "differs from the golden").
#[test]
#[ignore = "needs the base model and the fixture: cargo xtask core fetch"]
fn a_hosts_openmp_thread_caps_do_not_reach_the_driver() {
    let d = tempfile::tempdir().unwrap();
    let cases = d.path().join("cases/engine");
    fs::create_dir_all(&cases).unwrap();
    fs::write(
        cases.join("jfk4.json"),
        r#"{"id":"jfk4","spec":"x","since":"1.0","input":{"kind":"file","fixture":"jfk.wav"},"options":{"model":"base","threads":4},"expect":{"golden":true}}"#,
    )
    .unwrap();
    let a = args(d.path(), &["--bless"], "bless.jsonl");
    let blessed = driver(&a.iter().map(String::as_str).collect::<Vec<_>>());
    assert!(blessed.status.success(), "{}", text(&blessed));

    let a = args(d.path(), &["--check"], "check.jsonl");
    for (cap, value) in [
        ("OMP_THREAD_LIMIT", "1"),
        ("KMP_ALL_THREADS", "1"),
        ("KMP_DEVICE_THREAD_LIMIT", "1"),
        ("OMP_MAX_ACTIVE_LEVELS", "0"),
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_reference_driver"))
            .args(&a)
            .env(cap, value)
            .output()
            .unwrap();
        assert!(o.status.success(), "{cap}={value}: {}", text(&o));
    }
}
