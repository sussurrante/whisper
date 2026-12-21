//! Rules about goldens and releases that need no engine: what a patch must reproduce, and
//! (in `seals`) when a directory may be sealed.
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub type Version = (u64, u64, u64);

pub fn parse_version(s: &str) -> Option<Version> {
    let mut it = s.split('.').map(|p| p.parse::<u64>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

/// `<root>/<version>/<target>/` directories of every core version that has goldens.
pub struct Goldens {
    pub root: PathBuf,
    pub versions: BTreeMap<Version, (String, Vec<String>)>,
}

pub fn read_manifest(dir: &Path) -> Result<Value, String> {
    let p = dir.join("MANIFEST.json");
    serde_json::from_str(&fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?)
        .map_err(|e| format!("{}: {e}", p.display()))
}

impl Goldens {
    pub fn load(root: &Path) -> Result<Goldens, String> {
        let mut versions = BTreeMap::new();
        for e in fs::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(v) = parse_version(&name) else {
                continue;
            };
            let mut targets: Vec<String> = fs::read_dir(e.path())
                .map_err(|e| e.to_string())?
                .flatten()
                .filter(|t| t.path().join("MANIFEST.json").is_file())
                .map(|t| t.file_name().to_string_lossy().into_owned())
                .collect();
            targets.sort();
            versions.insert(v, (name, targets));
        }
        Ok(Goldens {
            root: root.to_path_buf(),
            versions,
        })
    }

    pub fn dir(&self, v: Version, target: &str) -> PathBuf {
        self.root.join(&self.versions[&v].0).join(target)
    }

    pub fn targets(&self, v: Version) -> &[String] {
        &self.versions[&v].1
    }

    /// Sealed: some target of the version is `released: true`.
    pub fn sealed(&self, v: Version) -> Result<bool, String> {
        for t in self.targets(v) {
            if read_manifest(&self.dir(v, t))?["released"] == true {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The golden files (case id, bytes) of one directory.
fn golden_files(dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut m = BTreeMap::new();
    for e in fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
    {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(case) = n.strip_suffix(".json").filter(|_| n != "MANIFEST.json") {
            m.insert(
                case.to_string(),
                fs::read(e.path()).map_err(|e| e.to_string())?,
            );
        }
    }
    Ok(m)
}

/// Every way `new` fails to reproduce `old` (one target's directories): a golden that is
/// missing or has other bytes, an engine commit, or a model or fixture hash that moved.
/// `core_version` and `released` are the release's business, and new cases are allowed.
pub fn reproduction_problems(old: &Path, new: &Path) -> Result<Vec<String>, String> {
    let mut p = Vec::new();
    let (go, gn) = (golden_files(old)?, golden_files(new)?);
    for (case, bytes) in &go {
        match gn.get(case) {
            None => p.push(format!("{case}: missing")),
            Some(b) if b != bytes => p.push(format!("{case}: bytes differ")),
            Some(_) => {}
        }
    }
    let (mo, mn) = (read_manifest(old)?, read_manifest(new)?);
    if mo["engine_commit"] != mn["engine_commit"] {
        p.push(format!(
            "engine_commit: {} became {} (an engine bump is a minor)",
            mo["engine_commit"], mn["engine_commit"]
        ));
    }
    for key in ["models", "fixtures"] {
        for (k, v) in mo[key].as_object().into_iter().flatten() {
            if mn[key].get(k) != Some(v) {
                p.push(format!("{key}.{k}: the input changed"));
            }
        }
    }
    Ok(p)
}

/// `release check-patch`.
pub fn check_patch(root: &Path, version: &str, drift_dir: &Path) -> Result<(), String> {
    let v = parse_version(version).ok_or_else(|| format!("'{version}' is not a version"))?;
    let g = Goldens::load(root)?;
    if !g.versions.contains_key(&v) {
        return Err(format!(
            "no goldens for core {version} under {}",
            root.display()
        ));
    }
    // Versions only go up: a core below a sealed one would reuse a number the consumers of the
    // sealed core already know.
    for (&hv, (hname, _)) in g.versions.range(v..) {
        if hv != v && g.sealed(hv)? {
            return Err(format!(
                "core {version} is lower than the sealed {hname}: a core version must be higher than every sealed one"
            ));
        }
    }
    let mut prev = None;
    for (&pv, (name, _)) in g.versions.range(..v).rev() {
        if g.sealed(pv)? {
            prev = Some((pv, name.clone()));
            break;
        }
    }
    let Some((pv, pname)) = prev else {
        let unreleased: Vec<&str> = g
            .versions
            .range(..v)
            .map(|(_, (n, _))| n.as_str())
            .collect();
        if unreleased.is_empty() {
            println!(
                "core {version}: no earlier sealed core, so nothing to reproduce (first release)"
            );
        } else {
            println!(
                "core {version}: no earlier sealed core ({} never released), so nothing to reproduce",
                unreleased.join(", ")
            );
        }
        return Ok(());
    };
    if (pv.0, pv.1) == (v.0, v.1) {
        let mut problems = Vec::new();
        for t in g.targets(pv) {
            if !g.targets(v).contains(t) {
                problems.push(format!(
                    "{t}: core {version} has no goldens for a target that {pname} has"
                ));
                continue;
            }
            for line in reproduction_problems(&g.dir(pv, t), &g.dir(v, t))? {
                problems.push(format!("{t}: {line}"));
            }
        }
        if !problems.is_empty() {
            return Err(format!(
                "core {version} is a patch of the sealed {pname} and must reproduce its goldens byte for byte:\n  {}",
                problems.join("\n  ")
            ));
        }
        println!(
            "core {version} reproduces the sealed {pname} goldens byte for byte ({} target(s))",
            g.targets(pv).len()
        );
        Ok(())
    } else {
        let report = drift_dir.join(format!("{pname}-to-{version}.md"));
        let text = fs::read_to_string(&report).map_err(|_| {
            format!(
                "core {version} is a minor or major over the sealed {pname}: it needs a drift report signed off by the maintainer at {} (`cargo xtask release drift`)",
                report.display()
            )
        })?;
        let signed = text.lines().any(|l| {
            l.strip_prefix("Signed off:")
                .is_some_and(|r| !r.trim().is_empty() && !r.contains("(pending)"))
        });
        if !signed {
            return Err(format!(
                "{} has no `Signed off: <maintainer> <date>` line",
                report.display()
            ));
        }
        println!(
            "core {version} over {pname}: drift report {} is signed off",
            report.display()
        );
        Ok(())
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `release check-seals`: sealing is a release step, so a directory may be `released: true` on
/// a branch only when `core-v<version>` exists in the repository; every target of a sealed
/// version is sealed; and each sealed golden matches the hash its manifest records.
pub fn check_seals(root: &Path, git_dir: &Path, allow_untagged: bool) -> Result<(), String> {
    let g = Goldens::load(root)?;
    let tags = std::process::Command::new("git")
        .current_dir(git_dir)
        .args(["tag", "--list", "core-v*"])
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !tags.status.success() {
        return Err(format!(
            "git tag: {}",
            String::from_utf8_lossy(&tags.stderr).trim()
        ));
    }
    let tags = String::from_utf8_lossy(&tags.stdout).into_owned();
    let mut problems = Vec::new();
    let mut sealed = 0;
    for (&v, (name, targets)) in &g.versions {
        if !g.sealed(v)? {
            continue;
        }
        sealed += 1;
        if !allow_untagged && !tags.lines().any(|t| t == format!("core-v{name}")) {
            problems.push(format!(
                "{name} is sealed but the tag core-v{name} does not exist: only a release seals (cargo xtask release apply-seal, after the release)"
            ));
        }
        for t in targets {
            let dir = g.dir(v, t);
            let m = read_manifest(&dir)?;
            if m["released"] != true {
                problems.push(format!(
                    "{name}/{t}: not sealed, but another target of {name} is"
                ));
            }
            for (case, want) in m["goldens"].as_object().into_iter().flatten() {
                let have = fs::read(dir.join(format!("{case}.json")))
                    .map(|b| sha256_hex(&b))
                    .unwrap_or_default();
                if want.as_str() != Some(have.as_str()) {
                    problems.push(format!(
                        "{name}/{t}: golden {case} does not match its manifest hash"
                    ));
                }
            }
        }
    }
    if problems.is_empty() {
        if allow_untagged {
            println!("{sealed} sealed core version(s), every target sealed, golden hashes matching (release tag not checked)");
        } else {
            println!("{sealed} sealed core version(s), each with its release tag, every target sealed and golden hashes matching");
        }
        Ok(())
    } else {
        Err(problems.join("\n  "))
    }
}

/// `release apply-seal`: the release workflow seals each target's manifest on that target's
/// runner (the reference driver's `--seal`, which only flips `released`) and uploads them as a
/// bundle `<target>/MANIFEST.json`. This copies them into the tree after checking that each
/// differs from the committed manifest in `released` and nothing else. All or nothing.
pub fn apply_seal(root: &Path, bundle: &Path) -> Result<(), String> {
    let mut jobs = Vec::new();
    for e in fs::read_dir(bundle)
        .map_err(|e| format!("{}: {e}", bundle.display()))?
        .flatten()
    {
        let src = e.path().join("MANIFEST.json");
        if !src.is_file() {
            continue;
        }
        let sealed = read_manifest(&e.path())?;
        let (Some(v), Some(t)) = (sealed["core_version"].as_str(), sealed["target"].as_str())
        else {
            return Err(format!("{}: no core_version or target", src.display()));
        };
        let dest = root.join(v).join(t);
        let committed = read_manifest(&dest)?;
        if committed["released"] == true {
            return Err(format!("{v}/{t} is already sealed"));
        }
        if sealed["released"] != true {
            return Err(format!("{}: not sealed", src.display()));
        }
        let strip = |m: &Value| {
            let mut m = m.clone();
            m.as_object_mut().map(|o| o.remove("released"));
            m
        };
        if strip(&sealed) != strip(&committed) {
            let keys: Vec<&String> = committed
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(k, v)| *k != "released" && sealed.get(k.as_str()) != Some(v))
                .map(|(k, _)| k)
                .collect();
            return Err(format!(
                "{v}/{t}: the sealed manifest differs from the committed one in more than `released` ({keys:?})"
            ));
        }
        jobs.push((src, dest.join("MANIFEST.json")));
    }
    if jobs.is_empty() {
        return Err(format!(
            "{}: no <target>/MANIFEST.json in the bundle",
            bundle.display()
        ));
    }
    for (src, dest) in &jobs {
        fs::copy(src, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        println!("sealed {}", dest.display());
    }
    Ok(())
}
