//! `cargo xtask core check-static-object` and `relink-static-object`: the symbol check on the
//! partially linked object (ADR 0006), and the proof that the check can fail. Both read the
//! `wsp_inputs.txt` that `whisper-sys/build.rs` leaves in its output directory.
use crate::partial_link::{self, Flavor, Inputs, Variant};
use std::fs;
use std::path::Path;
use std::process::Command;

fn flavor() -> Flavor {
    if cfg!(target_os = "macos") {
        Flavor::MachO
    } else {
        Flavor::Elf
    }
}

fn inputs(file: &Path) -> Result<Inputs, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    Inputs::from_text(&text)
}

fn nm(files: &[&Path]) -> Result<String, String> {
    let o = Command::new("nm")
        .arg(if flavor() == Flavor::Elf { "-P" } else { "-m" })
        .args(files)
        .output()
        .map_err(|e| format!("nm: {e}"))?;
    if !o.status.success() {
        return Err(format!("nm: {}", String::from_utf8_lossy(&o.stderr)));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The check: only the shim's C symbols global, nothing of OpenMP or the engine left undefined
/// and, on Linux, no C++ runtime symbol left undefined (so no `GLIBCXX` requirement can arise).
pub fn check(inputs_file: &Path, archive: &Path) -> Result<(), String> {
    let inputs = inputs(inputs_file)?;
    // The shim archive's own members: its global C symbols are what may stay global.
    let shim = partial_link::parse_nm(&nm(&[&inputs.shim])?, flavor());
    let allowed = partial_link::c_symbols(&shim);
    let stray = partial_link::shim_prefix_problems(&allowed);
    if !stray.is_empty() {
        return Err(stray.join("; "));
    }
    let obj = partial_link::parse_nm(&nm(&[archive])?, flavor());
    let found = partial_link::problems(&obj, &allowed, flavor() == Flavor::Elf);
    if found.is_empty() {
        println!(
            "{}: ok ({} global symbols, all the shim's: {})",
            archive.display(),
            allowed.len(),
            allowed.iter().cloned().collect::<Vec<_>>().join(", ")
        );
        Ok(())
    } else {
        Err(found
            .iter()
            .map(|p| format!("{}: {p}", archive.display()))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// Link the same inputs again, the given way, into `out`, and check the result. `shipped` is
/// the green control; the other variants are deliberately wrong, and the checker must reject
/// each (this command then exits non-zero, which is the red proof).
pub fn relink(inputs_file: &Path, variant: &str, out: &Path) -> Result<(), String> {
    let v = match variant {
        "shipped" => Variant::Shipped,
        "no-localize" => Variant::NoLocalize,
        "no-libomp" => Variant::NoLibomp,
        "no-runtime" => Variant::NoRuntime,
        other => {
            return Err(format!(
                "unknown variant `{other}` (shipped, no-localize, no-libomp, no-runtime)"
            ))
        }
    };
    let linked = partial_link::partial_link(&inputs(inputs_file)?, v, flavor(), out)?;
    println!("{variant}: {}", linked.log.trim());
    if linked.problems.is_empty() {
        println!("{variant}: ok, the checker found nothing");
        Ok(())
    } else {
        Err(linked
            .problems
            .iter()
            .map(|p| format!("{variant}: {p}"))
            .collect::<Vec<_>>()
            .join("\n"))
    }
}
