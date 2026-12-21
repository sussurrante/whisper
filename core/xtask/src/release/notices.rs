//! THIRD_PARTY_NOTICES (ADR 0006, #27 Q7): the hand-kept C/C++ entries, the licence texts taken
//! from the pinned sources, and (shared archive) cargo-about's Rust section; then the checks.
use std::fs;
use std::path::{Path, PathBuf};

pub struct Notices {
    pub kind: String,
    pub platform: String,
    pub native: PathBuf,
    pub rust: Option<PathBuf>,
    pub lock: Option<PathBuf>,
    pub libomp_license: PathBuf,
    pub engine_license: PathBuf,
    pub out: PathBuf,
}

fn read(p: &Path) -> Result<String, String> {
    fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Keep or drop the `<!-- linux-only:start -->` ... `<!-- linux-only:end -->` blocks.
fn platform_filter(text: &str, platform: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for line in text.lines() {
        match line.trim() {
            "<!-- linux-only:start -->" => skipping = platform != "linux",
            "<!-- linux-only:end -->" => skipping = false,
            _ if skipping => {}
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// `(name, version)` of every package in a Cargo.lock.
fn lock_packages(lock: &str) -> Vec<(String, String)> {
    let (mut v, mut name) = (Vec::new(), None);
    for l in lock.lines() {
        if let Some(n) = l
            .strip_prefix("name = \"")
            .and_then(|r| r.strip_suffix('"'))
        {
            name = Some(n.to_string());
        } else if let (Some(ver), Some(n)) = (
            l.strip_prefix("version = \"")
                .and_then(|r| r.strip_suffix('"')),
            name.take(),
        ) {
            v.push((n, ver.to_string()));
        }
    }
    v
}

pub fn check(text: &str, kind: &str, platform: &str, lock: Option<&str>) -> Result<(), String> {
    let mut missing: Vec<String> = Vec::new();
    let mut need = |what: &str, present: bool| {
        if !present {
            missing.push(what.to_string());
        }
    };
    need(
        "whisper.cpp and ggml (MIT)",
        text.contains("whisper.cpp and ggml (MIT)") && text.contains("The ggml authors"),
    );
    need(
        "LLVM OpenMP (statically linked libomp)",
        text.contains("LLVM OpenMP (Apache-2.0 WITH LLVM-exception)"),
    );
    need(
        "the LLVM Exceptions text of libomp's licence",
        text.contains("---- LLVM Exceptions to the Apache 2.0 License ----")
            && text.contains("As an exception, if, as a result of your compiling"),
    );
    if platform == "linux" {
        need(
            "libstdc++ / libgcc under the GCC Runtime Library Exception",
            text.contains("libstdc++") && text.contains("GCC Runtime Library Exception"),
        );
    }
    need(
        "no crates.io/crates/sussurrante-whisper* entry: our own crates are not third-party code and have no crates.io page",
        !text.contains("https://crates.io/crates/sussurrante-whisper"),
    );
    if kind == "shared" {
        need(
            "cargo-about's Rust dependencies",
            text.contains("## Rust dependencies"),
        );
        need(
            "the Rust standard library (MIT OR Apache-2.0), statically linked into the cdylib and the CLI",
            text.contains("Rust standard library (MIT OR Apache-2.0)"),
        );
        need(
            "the MPL-2.0 section",
            text.contains("Mozilla Public License 2.0"),
        );
        if let Some(lock) = lock {
            // Every Symphonia crate (MPL-2.0) of the lock, by its exact version.
            for (name, ver) in lock_packages(lock)
                .into_iter()
                .filter(|(n, _)| n.starts_with("symphonia"))
            {
                need(
                    &format!("the exact crates.io version of {name}: https://crates.io/crates/{name}/{ver}"),
                    text.contains(&format!("https://crates.io/crates/{name}/{ver}>")),
                );
            }
        }
    } else {
        need(
            "no Rust section in the static archive's notices",
            !text.contains("https://crates.io/crates/"),
        );
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "THIRD_PARTY_NOTICES is missing:\n  {}",
            missing.join("\n  ")
        ))
    }
}

pub fn run(n: &Notices) -> Result<(), String> {
    let mut t = String::from("# Third-party notices\n\nThe Native core (MIT) bundles the software below. Rust dependencies are generated from `Cargo.lock` with cargo-about; the C and C++ entries are kept by hand.\n\n");
    t.push_str(&platform_filter(&read(&n.native)?, &n.platform));
    t.push_str("\n### LLVM OpenMP: licence text (from the pinned openmp source release)\n\n```\n");
    t.push_str(read(&n.libomp_license)?.trim_end());
    t.push_str(
        "\n```\n\n### whisper.cpp and ggml: licence text (from the pinned engine source)\n\n```\n",
    );
    t.push_str(read(&n.engine_license)?.trim_end());
    t.push_str("\n```\n\n");
    let lock = match (&n.kind[..], &n.rust) {
        ("shared", Some(r)) => {
            t.push_str(&read(r)?);
            n.lock.as_ref().map(|l| read(l)).transpose()?
        }
        ("shared", None) => {
            return Err("a shared archive's notices need --rust (cargo-about's output)".into())
        }
        ("static", _) => None,
        (k, _) => return Err(format!("--kind is shared or static, not '{k}'")),
    };
    check(&t, &n.kind, &n.platform, lock.as_deref())?;
    fs::write(&n.out, t).map_err(|e| format!("{}: {e}", n.out.display()))
}
