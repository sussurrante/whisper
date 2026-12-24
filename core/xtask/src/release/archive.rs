//! The two archives per target (ADR 0006), and the pin file generated from them.
//!
//! Both are flat (no wrapping directory), so that unpacking one into
//! `<cache>/core/<version>/<target>/` is the install, and the cdylib's directory is what
//! `SUSSURRANTE_WHISPER_CORE_DIR` names. Reproducible: sorted entries, owner 0, a fixed time
//! (`SOURCE_DATE_EPOCH`, else 0), gzip with no name or time.
use super::goldens::sha256_hex;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub fn asset_name(version: &str, target: &str, kind: &str) -> String {
    match kind {
        "static" => format!("sussurrante-whisper-core-{version}-{target}-static.tar.gz"),
        _ => format!("sussurrante-whisper-core-{version}-{target}.tar.gz"),
    }
}

pub struct Package {
    pub kind: String,
    pub version: String,
    pub target: String,
    pub cli: Option<PathBuf>,
    pub cdylib: Option<PathBuf>,
    pub object: Option<PathBuf>,
    pub license: PathBuf,
    pub notices: PathBuf,
    pub out: PathBuf,
}

fn read(p: &Path) -> Result<Vec<u8>, String> {
    fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn package(p: &Package) -> Result<(), String> {
    // (name in the archive, bytes, mode)
    let mut files: BTreeMap<String, (Vec<u8>, u32)> = BTreeMap::new();
    files.insert("LICENSE".into(), (read(&p.license)?, 0o644));
    files.insert("THIRD_PARTY_NOTICES".into(), (read(&p.notices)?, 0o644));
    match p.kind.as_str() {
        "shared" => {
            let (Some(cli), Some(lib)) = (&p.cli, &p.cdylib) else {
                return Err("a shared archive needs --cli and --cdylib".into());
            };
            let lib_name = lib
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| {
                    *n == "libsussurrante_whisper.so" || *n == "libsussurrante_whisper.dylib"
                })
                .ok_or_else(|| {
                    format!("{}: not libsussurrante_whisper.so or .dylib", lib.display())
                })?;
            files.insert("sussurrante-whisper".into(), (read(cli)?, 0o755));
            files.insert(lib_name.into(), (read(lib)?, 0o644));
        }
        "static" => {
            let obj = p.object.as_ref().ok_or("a static archive needs --object")?;
            if obj.file_name().and_then(|n| n.to_str()) != Some("libwsp_engine.a") {
                return Err(format!("{}: not libwsp_engine.a", obj.display()));
            }
            files.insert("libwsp_engine.a".into(), (read(obj)?, 0o644));
        }
        other => return Err(format!("--kind is shared or static, not '{other}'")),
    }
    let mtime = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let mut tarball = Vec::new();
    {
        let mut b = tar::Builder::new(&mut tarball);
        for (name, (bytes, mode)) in &files {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(*mode);
            h.set_uid(0);
            h.set_gid(0);
            h.set_mtime(mtime);
            h.set_entry_type(tar::EntryType::Regular);
            b.append_data(&mut h, name, &bytes[..])
                .map_err(|e| e.to_string())?;
        }
        b.finish().map_err(|e| e.to_string())?;
    }
    let mut gz = Vec::new();
    {
        use std::io::Write;
        let mut e = flate2::GzBuilder::new()
            .mtime(0)
            .write(&mut gz, flate2::Compression::best());
        e.write_all(&tarball).map_err(|e| e.to_string())?;
        e.finish().map_err(|e| e.to_string())?;
    }
    fs::create_dir_all(&p.out).map_err(|e| e.to_string())?;
    let name = asset_name(&p.version, &p.target, &p.kind);
    fs::write(p.out.join(&name), &gz).map_err(|e| format!("{name}: {e}"))?;
    println!("{}  {name}", sha256_hex(&gz));
    Ok(())
}

/// The regular files of an archive: name to bytes.
fn unpack(archive: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let f = fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let mut a = tar::Archive::new(flate2::read::GzDecoder::new(f));
    let mut m = BTreeMap::new();
    for e in a.entries().map_err(|e| e.to_string())? {
        let mut e = e.map_err(|e| e.to_string())?;
        let name = e
            .path()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .into_owned();
        if name.contains('/') || name.contains("..") {
            return Err(format!(
                "{}: entry '{name}' is not a flat file name",
                archive.display()
            ));
        }
        let mut b = Vec::new();
        e.read_to_end(&mut b).map_err(|e| e.to_string())?;
        m.insert(name, b);
    }
    Ok(m)
}

pub struct Pin<'a> {
    pub dir: &'a Path,
    pub version: &'a str,
    pub tag: &'a str,
    pub repository: &'a str,
    pub targets: Vec<String>,
    /// Where the goldens of this version are, to record each target's goldens digest.
    pub goldens_root: Option<&'a Path>,
}

/// SHA-256 of the golden hashes of one target in sorted `<case> <sha256>\n` lines: the digest of
/// what the seal makes immutable, independent of the `released` flag.
pub fn goldens_digest(manifest: &Value) -> String {
    let mut lines = String::new();
    let mut e: Vec<(&String, &Value)> = manifest["goldens"]
        .as_object()
        .into_iter()
        .flatten()
        .collect();
    e.sort_by(|a, b| a.0.cmp(b.0));
    for (case, h) in e {
        lines.push_str(&format!("{case} {}\n", h.as_str().unwrap_or("")));
    }
    sha256_hex(lines.as_bytes())
}

pub fn pin_json(p: &Pin) -> Result<String, String> {
    if p.targets.is_empty() {
        return Err("no targets".into());
    }
    let mut targets = Map::new();
    let mut missing = Vec::new();
    for t in &p.targets {
        let mut entry = Map::new();
        for kind in ["shared", "static"] {
            let asset = asset_name(p.version, t, kind);
            let path = p.dir.join(&asset);
            if !path.is_file() {
                missing.push(asset);
                continue;
            }
            let bytes = read(&path)?;
            let files: Map<String, Value> = unpack(&path)?
                .into_iter()
                .filter(|(n, _)| n != "LICENSE" && n != "THIRD_PARTY_NOTICES")
                .map(|(n, b)| (n, Value::String(sha256_hex(&b))))
                .collect();
            entry.insert(
                kind.into(),
                json!({"asset": asset, "sha256": sha256_hex(&bytes), "size": bytes.len(), "files": files}),
            );
        }
        if let Some(root) = p.goldens_root {
            let m = super::goldens::read_manifest(&root.join(p.version).join(t))?;
            entry.insert("goldens_sha256".into(), Value::String(goldens_digest(&m)));
        }
        targets.insert(t.clone(), Value::Object(entry));
    }
    if !missing.is_empty() {
        return Err(format!(
            "missing archives in {}: {}",
            p.dir.display(),
            missing.join(", ")
        ));
    }
    let pin = json!({
        "schema": 1,
        "core_version": p.version,
        "tag": p.tag,
        "repository": p.repository,
        "targets": targets,
    });
    Ok(serde_json::to_string_pretty(&pin).map_err(|e| e.to_string())? + "\n")
}

/// Write the pin file, or with `check` fail unless `out` already holds exactly what the
/// archives say.
pub fn pin_file(p: &Pin, out: &Path, check: bool) -> Result<(), String> {
    let text = pin_json(p)?;
    if check {
        let have = fs::read_to_string(out).map_err(|e| format!("{}: {e}", out.display()))?;
        return if have == text {
            println!("{} matches the archives", out.display());
            Ok(())
        } else {
            Err(format!(
                "{} is not what the archives in {} say",
                out.display(),
                p.dir.display()
            ))
        };
    }
    fs::write(out, text).map_err(|e| format!("{}: {e}", out.display()))
}

/// What `cargo xtask conformance php` needs to run the PHP SDK against a core it has not
/// released: the shared archive of a built core directory, served from a fake mirror's core
/// directory as `<core_dir>/<tag>/<asset>`, and the pin file that pins it.
pub struct ConformanceRelease {
    /// The fake mirror's `--core-dir`.
    pub core_dir: PathBuf,
    /// The pin file for the SDK (the PHP driver's `--core-pin`).
    pub pin: PathBuf,
    pub version: String,
    pub target: String,
}

/// Packages the cdylib and CLI in `lib_dir` as the target's shared archive and pins it, through
/// the same functions the release workflow uses (`package`, `pin_json`). The core's own `info`
/// names the version and the target. The static archive the pin schema requires is a stand-in
/// (a PHP SDK never reads it). The result is scratch under `out`, never a release.
pub fn conformance_release(
    lib_dir: &Path,
    out: &Path,
    engine: Option<&Path>,
) -> Result<ConformanceRelease, String> {
    let cli = lib_dir.join("sussurrante-whisper");
    let output = std::process::Command::new(&cli)
        .arg("info")
        .output()
        .map_err(|e| format!("{}: {e}", cli.display()))?;
    if !output.status.success() {
        return Err(format!("{} info failed", cli.display()));
    }
    let info: Value = serde_json::from_slice(&output.stdout).map_err(|e| format!("info: {e}"))?;
    let (Some(version), Some(target)) = (info["core_version"].as_str(), info["target"].as_str())
    else {
        return Err("info has no core_version and target".into());
    };
    let library = ["libsussurrante_whisper.so", "libsussurrante_whisper.dylib"]
        .into_iter()
        .map(|n| lib_dir.join(n))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            format!(
                "no libsussurrante_whisper.so or .dylib in {}",
                lib_dir.display()
            )
        })?;
    let tag = format!("core-v{version}");
    let _ = fs::remove_dir_all(out);
    let release_dir = out.join(&tag);
    fs::create_dir_all(&release_dir).map_err(|e| e.to_string())?;
    let root = crate::root::find_root()?;
    let notices = out.join("THIRD_PARTY_NOTICES");
    fs::write(&notices, "conformance run: not a release\n").map_err(|e| e.to_string())?;
    let object = out.join("libwsp_engine.a");
    match engine {
        Some(e) => fs::copy(e, &object).map(drop),
        None => fs::write(
            &object,
            b"stand-in: the PHP SDK never reads the static archive\n",
        ),
    }
    .map_err(|e| e.to_string())?;
    for kind in ["shared", "static"] {
        package(&Package {
            kind: kind.into(),
            version: version.into(),
            target: target.into(),
            cli: Some(cli.clone()),
            cdylib: Some(library.clone()),
            object: Some(object.clone()),
            license: root.join("LICENSE"),
            notices: notices.clone(),
            out: release_dir.clone(),
        })?;
    }
    let pin = out.join("core-pin.json");
    pin_file(
        &Pin {
            dir: &release_dir,
            version,
            tag: &tag,
            repository: "sussurrante/whisper",
            targets: vec![target.into()],
            goldens_root: None,
        },
        &pin,
        false,
    )?;
    Ok(ConformanceRelease {
        core_dir: out.to_path_buf(),
        pin,
        version: version.into(),
        target: target.into(),
    })
}
