//! What a release tag means.
use std::path::PathBuf;

pub struct Tag {
    pub version: String,
    pub dry_run: bool,
}

fn is_version(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && (*p == "0" || !p.starts_with('0'))
        })
}

/// `core-v<major>.<minor>.<patch>` or the same with `-dryrun`. Nothing else: no other
/// pre-release suffix (a core version is only ever a plain semver triple, ADR 0006).
pub fn parse_tag(tag: &str) -> Result<Tag, String> {
    let rest = tag.strip_prefix("core-v").ok_or_else(|| {
        format!("'{tag}' is not a Native core tag (core-v<major>.<minor>.<patch>)")
    })?;
    let (version, dry_run) = match rest.strip_suffix("-dryrun") {
        Some(v) => (v, true),
        None => (rest, false),
    };
    if !is_version(version) {
        return Err(format!(
            "'{tag}': '{version}' is not a plain major.minor.patch version (only a `-dryrun` suffix is allowed)"
        ));
    }
    Ok(Tag {
        version: version.to_string(),
        dry_run,
    })
}

pub fn workspace_version(manifest: &std::path::Path) -> Result<String, String> {
    let text =
        std::fs::read_to_string(manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    text.lines()
        .find_map(|l| {
            l.strip_prefix("version = \"")
                .and_then(|r| r.strip_suffix('"'))
        })
        .map(str::to_string)
        .ok_or_else(|| format!("{}: no workspace version", manifest.display()))
}

pub fn run(tag: &str, manifest: Option<PathBuf>) -> Result<(), String> {
    let t = parse_tag(tag)?;
    let manifest = match manifest {
        Some(m) => m,
        None => crate::root::find_root()?.join("Cargo.toml"),
    };
    let have = workspace_version(&manifest)?;
    if have != t.version {
        return Err(format!(
            "tag {tag} names core {} but the workspace is at {have}",
            t.version
        ));
    }
    println!("version={}", t.version);
    println!("dry_run={}", t.dry_run);
    Ok(())
}
