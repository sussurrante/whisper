//! `cargo xtask core check-linux-binary`: the glibc floor, enforced by symbol versions
//! (ADR 0005). A release binary must need no `GLIBC_` version above the floor, no `GLIBCXX_` or
//! `CXXABI_` (libstdc++ is linked statically), and NEEDED only the libc family and `libgcc_s`
//! (which Rust's std requires).
use std::path::Path;
use std::process::Command;

/// The shared libraries a release binary may need.
const ALLOWED_NEEDED: &[&str] = &[
    "libc.so.6",
    "libm.so.6",
    "libdl.so.2",
    "libpthread.so.0",
    "librt.so.1",
    "libutil.so.1",
    "libgcc_s.so.1",
    "ld-linux-x86-64.so.2",
    "ld-linux-aarch64.so.1",
];

pub type Version = (u32, u32);

/// `major.minor`, or a longer version (`2.2.5`, `2.33.1`), of which the first two count.
pub fn parse_version(s: &str) -> Result<Version, String> {
    let bad = || format!("`{s}` is not a major.minor version");
    let mut parts = s.split('.');
    let n = |x: Option<&str>| x.ok_or_else(bad)?.parse().map_err(|_| bad());
    let v = (n(parts.next())?, n(parts.next())?);
    if parts.any(|p| p.parse::<u32>().is_err()) {
        return Err(bad());
    }
    Ok(v)
}

/// The NEEDED entries of `readelf -d` output.
pub fn needed(readelf_d: &str) -> Vec<String> {
    readelf_d
        .lines()
        .filter(|l| l.contains("(NEEDED)"))
        .filter_map(|l| {
            let open = l.rfind('[')?;
            let close = l.rfind(']')?;
            Some(l[open + 1..close].to_string())
        })
        .collect()
}

/// Every symbol-version tag in `objdump -T` output, e.g. `GLIBC_2.17` or `GLIBCXX_3.4.22`.
fn version_tags(objdump_t: &str) -> Vec<String> {
    objdump_t
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .filter(|w| {
            ["GLIBC_", "GLIBCXX_", "CXXABI_", "GCC_"]
                .iter()
                .any(|p| w.starts_with(p))
        })
        .map(String::from)
        .collect()
}

/// OpenMP runtime symbols *defined* in the dynamic symbol table (`objdump -T`): in an executable
/// or a library they interpose over another library's libgomp (ADR 0004, ADR 0006).
fn exported_openmp(objdump_t: &str) -> Vec<String> {
    let mut names: Vec<String> = objdump_t
        .lines()
        .filter(|l| !l.contains("*UND*"))
        .filter_map(|l| l.split_whitespace().last())
        .filter(|n| {
            ["GOMP_", "omp_", "ompt_", "kmp", "__kmp"]
                .iter()
                .any(|p| n.starts_with(p))
        })
        .map(String::from)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Everything wrong with a binary, given its `readelf -d` and `objdump -T` output.
pub fn problems(readelf_d: &str, objdump_t: &str, floor: Version) -> Vec<String> {
    let mut out = Vec::new();
    for lib in needed(readelf_d) {
        if !ALLOWED_NEEDED.contains(&lib.as_str()) {
            out.push(format!(
                "NEEDED {lib}: only the libc family and libgcc_s are allowed"
            ));
        }
    }
    let mut highest: Option<Version> = None;
    for tag in version_tags(objdump_t) {
        if let Some(v) = tag.strip_prefix("GLIBC_") {
            if v == "PRIVATE" {
                // The dynamic loader's own interface; it carries no version requirement.
                continue;
            }
            match parse_version(v) {
                Ok(v) => highest = highest.max(Some(v)),
                // e.g. GLIBC_ABI_DT_RELR, which needs glibc 2.36: never let it pass unjudged.
                Err(_) => out.push(format!(
                    "{tag}: not a glibc version; cannot be checked against the floor"
                )),
            }
        } else if tag.starts_with("GLIBCXX_") || tag.starts_with("CXXABI_") {
            out.push(format!("{tag}: libstdc++ must be linked statically"));
        }
    }
    let captured = exported_openmp(objdump_t);
    if !captured.is_empty() {
        out.push(format!(
            "exports OpenMP symbols, which would capture another library's GOMP_* calls: {}",
            captured.join(", ")
        ));
    }
    if let Some(h) = highest.filter(|h| *h > floor) {
        out.push(format!(
            "GLIBC_{}.{} is above the floor GLIBC_{}.{}",
            h.0, h.1, floor.0, floor.1
        ));
    }
    out.sort();
    out.dedup();
    out
}

fn tool(name: &str, args: &[&str], file: &Path) -> Result<String, String> {
    let o = Command::new(name)
        .args(args)
        .arg(file)
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "{name} {}: {}",
            file.display(),
            String::from_utf8_lossy(&o.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

pub fn run(files: &[std::path::PathBuf], floor: &str) -> Result<(), String> {
    let floor = parse_version(floor)?;
    let mut failed = Vec::new();
    for f in files {
        let found = problems(
            &tool("readelf", &["-d"], f)?,
            &tool("objdump", &["-T"], f)?,
            floor,
        );
        if found.is_empty() {
            println!("{}: ok (glibc floor {}.{})", f.display(), floor.0, floor.1);
        }
        for p in found {
            failed.push(format!("{}: {p}", f.display()));
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READELF: &str =
        " 0x0000000000000001 (NEEDED)             Shared library: [libgcc_s.so.1]\n \
        0x0000000000000001 (NEEDED)             Shared library: [libc.so.6]\n \
        0x0000000000000001 (NEEDED)             Shared library: [ld-linux-aarch64.so.1]\n \
        0x000000000000000e (SONAME)             Library soname: [libx.so]\n";
    const OBJDUMP: &str = "0000000000000000      DF *UND*  0000000000000000 (GLIBC_2.17) memcpy\n\
        0000000000000000      DF *UND*  0000000000000000 (GLIBC_2.28) fcntl64\n\
        0000000000000000      DF *UND*  0000000000000000 (GCC_3.0)    _Unwind_Resume\n";

    #[test]
    fn needed_lists_only_needed_entries() {
        assert_eq!(
            needed(READELF),
            ["libgcc_s.so.1", "libc.so.6", "ld-linux-aarch64.so.1"]
        );
    }

    #[test]
    fn a_binary_at_the_floor_with_the_allowed_libraries_passes() {
        assert!(problems(READELF, OBJDUMP, (2, 28)).is_empty());
    }

    #[test]
    fn a_glibc_symbol_above_the_floor_fails_and_two_digit_minors_compare_numerically() {
        let t = "(GLIBC_2.9) a\n(GLIBC_2.34) b\n";
        let p = problems(READELF, t, (2, 28));
        assert_eq!(p, ["GLIBC_2.34 is above the floor GLIBC_2.28"]);
        assert!(problems(READELF, "(GLIBC_2.9) a\n(GLIBC_2.17) b\n", (2, 28)).is_empty());
    }

    #[test]
    fn libstdcxx_versions_and_other_libraries_fail() {
        let r = format!("{READELF} 0x1 (NEEDED) Shared library: [libstdc++.so.6]\n 0x1 (NEEDED) Shared library: [libgomp.so.1]\n");
        let p = problems(&r, "(GLIBCXX_3.4.22) x\n(CXXABI_1.3.9) y\n", (2, 28));
        assert_eq!(p.len(), 4, "{p:?}");
        assert!(p.iter().any(|m| m.contains("libstdc++.so.6")));
        assert!(p.iter().any(|m| m.contains("libgomp.so.1")));
    }

    #[test]
    fn three_component_versions_compare_by_their_first_two() {
        assert!(problems(READELF, "(GLIBC_2.2.5) a\n(GLIBC_2.17) b\n", (2, 28)).is_empty());
        assert_eq!(
            problems(READELF, "(GLIBC_2.33.1) a\n", (2, 28)),
            ["GLIBC_2.33 is above the floor GLIBC_2.28"]
        );
    }

    #[test]
    fn an_unparseable_glibc_tag_fails_except_private() {
        // GLIBC_ABI_DT_RELR needs glibc 2.36: it must not slip through.
        let p = problems(READELF, "(GLIBC_ABI_DT_RELR) a\n", (2, 28));
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("GLIBC_ABI_DT_RELR"), "{p:?}");
        assert!(problems(READELF, "(GLIBC_PRIVATE) a\n(GLIBC_2.17) b\n", (2, 28)).is_empty());
    }

    #[test]
    fn an_exported_openmp_symbol_fails_but_an_imported_one_is_not_this_checks_business() {
        // A defined GOMP_* in the dynamic symbol table is what captures another library's calls
        // (research/rust-static-link.md); a `*UND*` one is a different problem (NEEDED).
        let t = "0000000000001000 g    DF .text  0000000000000010  Base  GOMP_parallel\n\
                 0000000000002000 g    DF .text  0000000000000010  Base  omp_get_num_threads\n\
                 0000000000003000 g    DF .text  0000000000000010  Base  __kmpc_fork_call\n\
                 0000000000000000      DF *UND*  0000000000000000 (GLIBC_2.17) memcpy\n\
                 0000000000000000      DF *UND*  0000000000000000  GOMP_barrier\n\
                 0000000000004000 g    DF .text  0000000000000010  Base  wsp_info\n";
        let p = problems(READELF, t, (2, 28));
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].contains("GOMP_parallel")
                && p[0].contains("omp_get_num_threads")
                && p[0].contains("__kmpc_fork_call"),
            "{p:?}"
        );
    }

    #[test]
    fn versions_parse() {
        assert_eq!(parse_version("2.28"), Ok((2, 28)));
        assert!(parse_version("2").is_err());
        assert!(parse_version("x.y").is_err());
    }
}
