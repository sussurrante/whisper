//! `cargo xtask release package` and `release pin-file`: the two archives per target, and the
//! pin file generated from them.
mod common;
use common::*;
use std::fs;
use std::io::Read;
use std::path::Path;

fn write(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let p = dir.join(name);
    fs::write(&p, bytes).unwrap();
    p.to_str().unwrap().to_string()
}

fn entries(archive: &Path) -> Vec<(String, u32, Vec<u8>)> {
    let f = fs::File::open(archive).unwrap();
    let mut a = tar::Archive::new(flate2::read::GzDecoder::new(f));
    a.entries()
        .unwrap()
        .map(|e| {
            let mut e = e.unwrap();
            let name = e.path().unwrap().to_string_lossy().into_owned();
            let mode = e.header().mode().unwrap();
            let mut b = Vec::new();
            e.read_to_end(&mut b).unwrap();
            (name, mode, b)
        })
        .collect()
}

struct Inputs {
    _dir: tempfile::TempDir,
    cli: String,
    lib: String,
    obj: String,
    license: String,
    notices: String,
}

fn inputs(lib_name: &str) -> Inputs {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    Inputs {
        cli: write(p, "sussurrante-whisper", b"#cli bytes"),
        lib: write(p, lib_name, b"cdylib bytes"),
        obj: write(p, "libwsp_engine.a", b"engine object"),
        license: write(p, "LICENSE", b"MIT"),
        notices: write(p, "THIRD_PARTY_NOTICES", b"notices"),
        _dir: dir,
    }
}

fn package(i: &Inputs, kind: &str, target: &str, out: &Path) -> std::process::Output {
    let mut args = vec![
        "release",
        "package",
        "--kind",
        kind,
        "--version",
        "0.1.0",
        "--target",
        target,
        "--license",
        &i.license,
        "--notices",
        &i.notices,
        "--out",
        out.to_str().unwrap(),
    ];
    if kind == "shared" {
        args.extend(["--cli", &i.cli, "--cdylib", &i.lib]);
    } else {
        args.extend(["--object", &i.obj]);
    }
    xtask(&args)
}

#[test]
fn the_shared_archive_holds_the_cdylib_cli_licence_and_notices_flat() {
    let i = inputs("libsussurrante_whisper.so");
    let outd = tempfile::tempdir().unwrap();
    let o = package(&i, "shared", "linux-x86_64-v3", outd.path());
    assert!(o.status.success(), "{}", err(&o));
    let a = outd
        .path()
        .join("sussurrante-whisper-core-0.1.0-linux-x86_64-v3.tar.gz");
    let e = entries(&a);
    let names: Vec<&str> = e.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "LICENSE",
            "THIRD_PARTY_NOTICES",
            "libsussurrante_whisper.so",
            "sussurrante-whisper"
        ]
    );
    let cli = e
        .iter()
        .find(|(n, _, _)| n == "sussurrante-whisper")
        .unwrap();
    assert_eq!(cli.1 & 0o777, 0o755);
    assert_eq!(cli.2, b"#cli bytes");
    // It prints what the checksum line would be.
    let want = sha(&fs::read(&a).unwrap());
    assert!(
        out_has(
            &o,
            &format!("{want}  sussurrante-whisper-core-0.1.0-linux-x86_64-v3.tar.gz")
        ),
        "{}",
        out(&o)
    );
}

fn out_has(o: &std::process::Output, s: &str) -> bool {
    out(o).contains(s)
}

#[test]
fn a_dylib_is_named_for_macos_and_the_static_archive_holds_the_object() {
    let i = inputs("libsussurrante_whisper.dylib");
    let outd = tempfile::tempdir().unwrap();
    assert!(package(&i, "shared", "macos-arm64", outd.path())
        .status
        .success());
    assert!(package(&i, "static", "macos-arm64", outd.path())
        .status
        .success());
    let shared = entries(
        &outd
            .path()
            .join("sussurrante-whisper-core-0.1.0-macos-arm64.tar.gz"),
    );
    assert!(shared
        .iter()
        .any(|(n, _, _)| n == "libsussurrante_whisper.dylib"));
    let st = entries(
        &outd
            .path()
            .join("sussurrante-whisper-core-0.1.0-macos-arm64-static.tar.gz"),
    );
    let names: Vec<&str> = st.iter().map(|(n, _, _)| n.as_str()).collect();
    assert_eq!(names, ["LICENSE", "THIRD_PARTY_NOTICES", "libwsp_engine.a"]);
}

#[test]
fn the_same_inputs_give_the_same_archive_bytes() {
    let i = inputs("libsussurrante_whisper.so");
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    package(&i, "shared", "linux-arm64-v8.2", a.path());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    package(&i, "shared", "linux-arm64-v8.2", b.path());
    let n = "sussurrante-whisper-core-0.1.0-linux-arm64-v8.2.tar.gz";
    assert_eq!(
        fs::read(a.path().join(n)).unwrap(),
        fs::read(b.path().join(n)).unwrap()
    );
}

fn all_archives(targets: &[&str]) -> (tempfile::TempDir, Inputs) {
    let i = inputs("libsussurrante_whisper.so");
    let outd = tempfile::tempdir().unwrap();
    for t in targets {
        assert!(package(&i, "shared", t, outd.path()).status.success());
        assert!(package(&i, "static", t, outd.path()).status.success());
    }
    (outd, i)
}

fn pin(dir: &Path, out: &Path, targets: &str) -> std::process::Output {
    xtask(&[
        "release",
        "pin-file",
        "--dir",
        dir.to_str().unwrap(),
        "--version",
        "0.1.0",
        "--tag",
        "core-v0.1.0",
        "--repository",
        "sussurrante/whisper",
        "--targets",
        targets,
        "--out",
        out.to_str().unwrap(),
    ])
}

#[test]
fn the_pin_file_holds_the_hash_of_each_archive_and_of_the_files_inside_the_shared_one() {
    let t = ["linux-x86_64-v3", "macos-arm64"];
    let (dir, _i) = all_archives(&t);
    let f = dir.path().join("core-pin.json");
    let o = pin(dir.path(), &f, &t.join(","));
    assert!(o.status.success(), "{}", err(&o));
    let p: serde_json::Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    // The generated file satisfies the schema in spec/ that the SDKs are written against.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../spec/schemas/core-pin.schema.json")).unwrap();
    let v = jsonschema::validator_for(&schema).unwrap();
    assert!(
        v.is_valid(&p),
        "{:?}",
        v.iter_errors(&p).map(|e| e.to_string()).collect::<Vec<_>>()
    );
    assert_eq!(p["schema"], 1);
    assert_eq!(p["core_version"], "0.1.0");
    assert_eq!(p["tag"], "core-v0.1.0");
    assert_eq!(p["repository"], "sussurrante/whisper");
    let m = &p["targets"]["macos-arm64"];
    let shared = dir
        .path()
        .join("sussurrante-whisper-core-0.1.0-macos-arm64.tar.gz");
    assert_eq!(
        m["shared"]["asset"],
        "sussurrante-whisper-core-0.1.0-macos-arm64.tar.gz"
    );
    assert_eq!(m["shared"]["sha256"], sha(&fs::read(&shared).unwrap()));
    assert_eq!(m["shared"]["size"], fs::metadata(&shared).unwrap().len());
    assert_eq!(
        m["shared"]["files"]["libsussurrante_whisper.so"],
        sha(b"cdylib bytes")
    );
    assert_eq!(
        m["shared"]["files"]["sussurrante-whisper"],
        sha(b"#cli bytes")
    );
    assert_eq!(
        m["static"]["files"]["libwsp_engine.a"],
        sha(b"engine object")
    );
    assert_eq!(
        m["static"]["sha256"],
        sha(&fs::read(
            dir.path()
                .join("sussurrante-whisper-core-0.1.0-macos-arm64-static.tar.gz")
        )
        .unwrap())
    );
}

#[test]
fn a_missing_archive_or_an_unexpected_target_is_refused() {
    let (dir, _i) = all_archives(&["linux-x86_64-v3"]);
    let f = dir.path().join("core-pin.json");
    let o = pin(dir.path(), &f, "linux-x86_64-v3,macos-arm64");
    assert!(!o.status.success());
    assert!(err(&o).contains("macos-arm64"), "{}", err(&o));
    assert!(!f.exists(), "no half-made pin file");
    let o = pin(dir.path(), &f, "");
    assert!(!o.status.success());
}

#[test]
fn check_fails_on_a_pin_file_that_is_not_what_the_archives_say() {
    let t = ["linux-x86_64-v3"];
    let (dir, _i) = all_archives(&t);
    let f = dir.path().join("core-pin.json");
    assert!(pin(dir.path(), &f, "linux-x86_64-v3").status.success());
    let args = |check: bool| {
        let mut a = vec![
            "release",
            "pin-file",
            "--dir",
            dir.path().to_str().unwrap(),
            "--version",
            "0.1.0",
            "--tag",
            "core-v0.1.0",
            "--repository",
            "sussurrante/whisper",
            "--targets",
            "linux-x86_64-v3",
            "--out",
            f.to_str().unwrap(),
        ];
        if check {
            a.push("--check");
        }
        xtask(&a)
    };
    assert!(args(true).status.success());
    let edited = fs::read_to_string(&f).unwrap().replacen('a', "b", 1);
    fs::write(&f, edited).unwrap();
    assert!(!args(true).status.success());
}
