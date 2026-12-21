//! The partial link (ADR 0006): whisper.cpp, ggml, the shim, libomp and, on Linux, the static
//! libstdc++ and libgcc become ONE relocatable object (`ld -r`) in which only the shim's C
//! symbols stay global. Included by `build.rs` (which makes the object) and by `xtask` (which
//! checks it, and builds deliberately wrong ones to prove the checker can fail).
#![allow(dead_code)]
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    /// ELF; symbols read from `nm -P`.
    Elf,
    /// Mach-O; symbols read from `nm -m`, names carry a leading underscore.
    MachO,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sym {
    pub name: String,
    pub defined: bool,
    /// External in the symbol table, private externs included: a private extern in an object
    /// still takes part in symbol resolution at the final link, so it can still clash.
    pub global: bool,
    /// `STB_GNU_UNIQUE` (`u` in `nm`): the C++ statics GCC emits for inline variables. `objcopy`
    /// can't localize one, but `--weaken-symbols` turns it into a plain weak symbol.
    pub unique: bool,
    /// The `nm` line, for messages.
    pub raw: String,
}

/// The symbols of `nm -P` (ELF) or `nm -m` (Mach-O) output. Archive member headers
/// (`lib.a[x.o]:`) and blank lines are skipped.
pub fn parse_nm(text: &str, flavor: Flavor) -> Vec<Sym> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.ends_with(':') {
            continue;
        }
        match flavor {
            Flavor::Elf => {
                let mut it = line.split_whitespace();
                let (Some(name), Some(kind)) = (it.next(), it.next()) else {
                    continue;
                };
                let Some(c) = kind.chars().next().filter(|_| kind.len() == 1) else {
                    continue;
                };
                // `w` and `v` are weak *undefined*; `W` and `V` are weak defined. Debug,
                // absolute-local and unknown entries are not part of the link.
                let (defined, global) = match c {
                    'U' | 'w' | 'v' => (false, true),
                    'N' | 'n' | '-' | '?' | 'a' => continue,
                    'u' => (true, true),
                    c => (true, c.is_ascii_uppercase()),
                };
                out.push(Sym {
                    name: name.to_string(),
                    defined,
                    global,
                    unique: c == 'u',
                    raw: line.to_string(),
                });
            }
            Flavor::MachO => {
                let (Some(open), Some(close)) = (line.find('('), line.find(')')) else {
                    continue;
                };
                let section = &line[open + 1..close];
                let rest = line[close + 1..].trim();
                let Some(name) = rest.split_whitespace().last() else {
                    continue;
                };
                let flags = rest[..rest.len() - name.len()].trim();
                out.push(Sym {
                    name: name.strip_prefix('_').unwrap_or(name).to_string(),
                    defined: !section.contains("undefined"),
                    global: !flags.contains("non-external"),
                    unique: false,
                    raw: line.to_string(),
                });
            }
        }
    }
    out
}

/// The shim's C symbols: global, defined, and a plain C identifier (not C++-mangled, and not a
/// compiler artefact such as `DW.ref.__gxx_personality_v0`).
pub fn c_symbols(syms: &[Sym]) -> BTreeSet<String> {
    let identifier = |n: &str| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    syms.iter()
        .filter(|s| s.defined && s.global && !s.name.starts_with("_Z") && identifier(&s.name))
        .map(|s| s.name.clone())
        .collect()
}

/// Every global the shim defines must be a `wsp_shim_*`: a stray `extern "C"` function in
/// `shim.cpp` would otherwise become part of the object's surface (and could collide).
pub fn shim_prefix_problems(allowed: &BTreeSet<String>) -> Vec<String> {
    let stray: Vec<&str> = allowed
        .iter()
        .map(String::as_str)
        .filter(|n| !n.starts_with("wsp_shim_"))
        .collect();
    listed("shim globals not named wsp_shim_*", stray)
        .into_iter()
        .collect()
}

/// Names that must be resolved inside the object: the OpenMP runtime (a GOMP_* call left
/// undefined binds to whatever the final link or the loader finds) and the engine.
fn is_engine_or_openmp(name: &str) -> bool {
    [
        "GOMP_", "omp_", "ompt_", "kmp", "__kmp", "whisper_", "ggml_", "gguf_",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// libstdc++ and its ABI runtime. `__cxa_atexit`, `__cxa_finalize` and
/// `__cxa_thread_atexit_impl` are glibc's; `_Unwind_*` is libgcc_s's (Rust's std needs it).
fn is_cxx_runtime(name: &str) -> bool {
    const GLIBC: [&str; 3] = ["__cxa_atexit", "__cxa_finalize", "__cxa_thread_atexit_impl"];
    if GLIBC.contains(&name) {
        return false;
    }
    // `_ZGTt*` are libitm's transactional clones, referenced weakly (null without -fgnu-tm).
    if name.starts_with("_ZGTt") {
        return false;
    }
    name.starts_with("_Z") || name.starts_with("__cxa_") || name.starts_with("__gxx_")
}

fn listed(what: &str, mut names: Vec<&str>) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    names.sort_unstable();
    names.dedup();
    let shown: Vec<&str> = names.iter().take(8).copied().collect();
    let more = if names.len() > shown.len() {
        format!(", and {} more", names.len() - shown.len())
    } else {
        String::new()
    };
    Some(format!(
        "{} {what}: {}{more}",
        names.len(),
        shown.join(", ")
    ))
}

/// Everything wrong with an object, given its symbols and the set of names allowed to be
/// global (the shim's C symbols). `embedded_cxx`: the C++ runtime is inside the object (Linux),
/// so no C++ symbol may stay undefined, and with it no `GLIBCXX` requirement can arise.
pub fn problems(syms: &[Sym], allowed: &BTreeSet<String>, embedded_cxx: bool) -> Vec<String> {
    let mut out = Vec::new();
    let defined_global: BTreeSet<&str> = syms
        .iter()
        .filter(|s| s.defined && s.global)
        .map(|s| s.name.as_str())
        .collect();
    let extra: Vec<&str> = defined_global
        .iter()
        .copied()
        .filter(|n| !allowed.contains(*n))
        .collect();
    // The nm line says how a stubborn symbol is defined (common, weak, private extern).
    let described: Vec<String> = extra
        .iter()
        .map(|n| {
            let raw = syms.iter().find(|s| s.defined && s.global && s.name == *n);
            format!("{n} [{}]", raw.map(|s| s.raw.as_str()).unwrap_or(""))
        })
        .collect();
    out.extend(listed(
        "global symbols besides the shim's",
        described.iter().map(String::as_str).collect(),
    ));
    let missing: Vec<&str> = allowed
        .iter()
        .map(String::as_str)
        .filter(|n| !defined_global.contains(n))
        .collect();
    out.extend(listed(
        "shim symbols missing (not global and defined)",
        missing,
    ));
    let undefined = || syms.iter().filter(|s| !s.defined).map(|s| s.name.as_str());
    out.extend(listed(
        "unresolved OpenMP or engine symbols (left to the final link)",
        undefined().filter(|n| is_engine_or_openmp(n)).collect(),
    ));
    if embedded_cxx {
        out.extend(listed(
            "unresolved C++ runtime symbols (libstdc++ is not embedded)",
            undefined().filter(|n| is_cxx_runtime(n)).collect(),
        ));
    }
    out
}

/// Mach-O assembler that defines every common symbol in `nm -m` output for real (zero-filled,
/// same size and alignment), or an empty string when there is none. The name is taken from the
/// raw line, with its underscore: libomp's lock names are not ordinary C identifiers.
pub fn common_definitions(syms: &[Sym]) -> String {
    let mut out = String::new();
    for s in syms
        .iter()
        .filter(|s| s.defined && s.raw.contains("(common)"))
    {
        let size = s
            .raw
            .split_whitespace()
            .next()
            .and_then(|v| u64::from_str_radix(v, 16).ok());
        let align = s
            .raw
            .split("(alignment 2^")
            .nth(1)
            .and_then(|a| a.split(')').next())
            .and_then(|a| a.parse::<u32>().ok());
        let name = s.raw.split_whitespace().last();
        if let (Some(size), Some(align), Some(name)) = (size, align, name) {
            out +=
                &format!(".globl \"{name}\"\n.zerofill __DATA,__bss,\"{name}\",{size},{align}\n");
        }
    }
    out
}

/// What goes into the object, in link order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inputs {
    /// The shim's static archive: its members are linked whole, and its C symbols are the
    /// only ones left global.
    pub shim: PathBuf,
    /// whisper.cpp and ggml (members are pulled as they are referenced).
    pub engine: Vec<PathBuf>,
    /// The static LLVM libomp, when OpenMP is on.
    pub libomp: Option<PathBuf>,
    /// Linux: the compiler's `libstdc++.a` and `libgcc.a` (the first removes every `GLIBCXX`
    /// requirement, the second the compiler-version-specific helpers such as arm64's outline
    /// atomics, which an older libgcc on the user's machine lacks). Empty on macOS, which
    /// links the system libc++.
    pub runtime: Vec<PathBuf>,
}

impl Inputs {
    /// One `key=path` per line (`shim`, `engine`, `libomp`, `runtime`): what `build.rs` leaves
    /// beside the object so `xtask` can relink it the wrong way.
    pub fn to_text(&self) -> String {
        let mut t = format!("shim={}\n", self.shim.display());
        for e in &self.engine {
            t += &format!("engine={}\n", e.display());
        }
        if let Some(o) = &self.libomp {
            t += &format!("libomp={}\n", o.display());
        }
        for r in &self.runtime {
            t += &format!("runtime={}\n", r.display());
        }
        t
    }

    pub fn from_text(text: &str) -> Result<Inputs, String> {
        let mut inputs = Inputs {
            shim: PathBuf::new(),
            engine: vec![],
            libomp: None,
            runtime: vec![],
        };
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| format!("bad inputs line `{line}`"))?;
            let v = PathBuf::from(v);
            match k {
                "shim" => inputs.shim = v,
                "engine" => inputs.engine.push(v),
                "libomp" => inputs.libomp = Some(v),
                "runtime" => inputs.runtime.push(v),
                _ => return Err(format!("unknown inputs key `{k}`")),
            }
        }
        if inputs.shim.as_os_str().is_empty() {
            return Err("no `shim=` line".into());
        }
        Ok(inputs)
    }
}

/// How to link. Only `Shipped` is what the core ships; the others are the checker's red cases.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Shipped,
    /// `ld -r` only: every global of whisper.cpp, ggml and libomp stays global.
    NoLocalize,
    /// libomp left out: ggml's `GOMP_*` calls stay undefined, for the final link to capture.
    NoLibomp,
    /// libstdc++ and libgcc left out: the final link brings its own, with its own `GLIBCXX`.
    NoRuntime,
}

pub struct Linked {
    /// `ar` archive holding the one object (`ld -r` output, localized), for `static=`.
    pub archive: PathBuf,
    /// Problems the symbol check found; empty for a good object.
    pub problems: Vec<String>,
    /// Which route made it, and what the tools said on the way (shown in build logs).
    pub log: String,
}

fn run(cmd: &mut Command) -> Result<String, String> {
    let o = cmd.output().map_err(|e| format!("{cmd:?}: {e}"))?;
    if !o.status.success() {
        return Err(format!("{cmd:?}: {}", String::from_utf8_lossy(&o.stderr)));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn nm(files: &[PathBuf], flavor: Flavor) -> Result<Vec<Sym>, String> {
    let mut c = Command::new("nm");
    c.arg(if flavor == Flavor::Elf { "-P" } else { "-m" })
        .args(files);
    Ok(parse_nm(&run(&mut c)?, flavor))
}

fn extract(archive: &Path, dir: &Path) -> Result<Vec<PathBuf>, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let listing = run(Command::new("ar").arg("t").arg(archive))?;
    run(Command::new("ar").arg("x").arg(archive).current_dir(dir))?;
    Ok(listing
        .lines()
        .filter(|l| !l.starts_with("__.SYMDEF"))
        .map(|n| dir.join(n))
        .collect())
}

/// Link `inputs` into one object in `work`, keep only the shim's C symbols global, check it,
/// and wrap it in `<work>/libwsp_engine.a`.
pub fn partial_link(
    inputs: &Inputs,
    variant: Variant,
    flavor: Flavor,
    work: &Path,
) -> Result<Linked, String> {
    fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let work = fs::canonicalize(work).map_err(|e| e.to_string())?;
    let shim_objs = extract(
        &fs::canonicalize(&inputs.shim).map_err(|e| format!("{}: {e}", inputs.shim.display()))?,
        &work.join("shim"),
    )?;
    let allowed = c_symbols(&nm(&shim_objs, flavor)?);
    if allowed.is_empty() {
        return Err("the shim defines no global C symbol".into());
    }
    let stray = shim_prefix_problems(&allowed);
    if !stray.is_empty() {
        return Err(stray.join("; "));
    }
    let prefix = if flavor == Flavor::MachO { "_" } else { "" };
    let keep = work.join("keep.txt");
    let list: String = allowed.iter().map(|n| format!("{prefix}{n}\n")).collect();
    fs::write(&keep, list).map_err(|e| e.to_string())?;

    let libs = |extra: &[PathBuf]| -> Vec<PathBuf> {
        let mut v = inputs.engine.clone();
        if variant != Variant::NoLibomp {
            v.extend(inputs.libomp.clone());
        }
        if variant != Variant::NoRuntime {
            v.extend(extra.iter().cloned());
        }
        v
    };
    let libs = libs(&inputs.runtime);
    let merged = work.join("merged.o");
    let object = work.join("wsp_engine.o");
    let mut log = String::new();

    let ld = |exported: Option<&Path>, extra: &[PathBuf]| -> Result<(), String> {
        let mut c = Command::new("ld");
        c.arg("-r").arg("-o").arg(&merged);
        match flavor {
            Flavor::Elf => {
                // -d: give common symbols (GCC's `.gomp_critical_user_*` locks) space now, so
                // they are ordinary symbols that can be made local. -u: libstdc++ refers to
                // `__cxa_pure_virtual` weakly, which pulls nothing from an archive; a vtable
                // slot would then be null.
                c.args(["-d", "-u", "__cxa_pure_virtual"])
                    .args(&shim_objs)
                    .arg("--start-group")
                    .args(&libs)
                    .arg("--end-group");
            }
            Flavor::MachO => {
                // (No `-d`: this ld does not know it with -r.)
                c.env("MACOSX_DEPLOYMENT_TARGET", "11.0")
                    .args(["-arch", "arm64", "-all_load"]);
                if let Some(list) = exported {
                    c.arg("-exported_symbols_list").arg(list);
                }
                c.args(extra).args(&shim_objs).args(&libs);
            }
        }
        run(&mut c).map(|_| ())
    };
    let expect_cxx = flavor == Flavor::Elf;
    let check = |file: &Path| -> Result<Vec<String>, String> {
        Ok(problems(
            &nm(&[file.to_path_buf()], flavor)?,
            &allowed,
            expect_cxx,
        ))
    };

    match flavor {
        Flavor::Elf => {
            ld(None, &[])?;
            if variant == Variant::NoLocalize {
                fs::copy(&merged, &object).map_err(|e| e.to_string())?;
                log += "ld -r only (no localization)\n";
            } else {
                // objcopy leaves STB_GNU_UNIQUE symbols alone: weaken them first.
                let unique: String = nm(std::slice::from_ref(&merged), flavor)?
                    .iter()
                    .filter(|s| s.unique)
                    .map(|s| format!("{}\n", s.name))
                    .collect();
                let weak = work.join("weaken.txt");
                let weakened = work.join("weakened.o");
                if unique.is_empty() {
                    // (objcopy refuses an empty list.)
                    fs::copy(&merged, &weakened).map_err(|e| e.to_string())?;
                } else {
                    fs::write(&weak, unique).map_err(|e| e.to_string())?;
                    run(Command::new("objcopy")
                        .arg(format!("--weaken-symbols={}", weak.display()))
                        .arg(&merged)
                        .arg(&weakened))?;
                }
                run(Command::new("objcopy")
                    .arg(format!("--keep-global-symbols={}", keep.display()))
                    .arg(&weakened)
                    .arg(&object))?;
                log +=
                    "ld -r -d, objcopy --weaken-symbols (GNU unique), then --keep-global-symbols\n";
            }
        }
        Flavor::MachO => {
            // Neither route can make a common symbol local. ggml's are avoided with
            // -fno-common (build.rs); libomp's `.gomp_critical_user_*` locks stay common even
            // with it (CI). A real definition of the same name wins over a common in
            // `ld -r`, so link a generated object that defines each one first.
            ld(None, &[])?;
            let mut defs: Vec<PathBuf> = vec![];
            let commons = common_definitions(&nm(std::slice::from_ref(&merged), flavor)?);
            if !commons.is_empty() {
                let asm = work.join("commons.s");
                fs::write(&asm, &commons).map_err(|e| e.to_string())?;
                let o = work.join("commons.o");
                run(Command::new("cc")
                    .args(["-c", "-arch", "arm64", "-o"])
                    .arg(&o)
                    .arg(&asm))?;
                defs.push(o);
                log += &format!("defined common symbols: {}\n", commons.replace('\n', "; "));
            }
            if variant == Variant::NoLocalize {
                ld(None, &defs)?;
                fs::copy(&merged, &object).map_err(|e| e.to_string())?;
                log += "ld -r only (no localization)\n";
            } else {
                // ADR 0006's two routes, in its order: `ld -r -exported_symbols_list`, then
                // `nmedit -s` on a plain `ld -r` object. The first is kept only if the check
                // passes: an unlisted global may come out as a private extern, which the
                // final link still resolves against.
                let first = ld(Some(&keep), &defs).and_then(|_| check(&merged));
                match first {
                    Ok(p) if p.is_empty() => {
                        fs::copy(&merged, &object).map_err(|e| e.to_string())?;
                        log += "ld -r -exported_symbols_list\n";
                    }
                    other => {
                        log += &format!(
                            "ld -r -exported_symbols_list did not give a clean object ({}); falling back to nmedit -s\n",
                            match other {
                                Ok(p) => p.join("; "),
                                Err(e) => e,
                            }
                        );
                        ld(None, &defs)?;
                        fs::copy(&merged, &object).map_err(|e| e.to_string())?;
                        run(Command::new("nmedit").arg("-s").arg(&keep).arg(&object))?;
                        log += "ld -r, then nmedit -s\n";
                    }
                }
            }
        }
    }
    let archive = work.join("libwsp_engine.a");
    let _ = fs::remove_file(&archive);
    run(Command::new("ar").arg("rcs").arg(&archive).arg(&object))?;
    Ok(Linked {
        archive,
        problems: check(&object)?,
        log,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    const ELF_OK: &str = "\
wsp_shim_init T 0000000000000010 20
wsp_shim_full T 0000000000000040 30
_ZN4whis3fooEv t 0000000000000080 10
GOMP_parallel t 00000000000000a0 10
_ZNSt6vectorIiE9push_backEv t 0 0
__cxa_atexit U
memcpy U
__gmon_start__ w
";

    #[test]
    fn parses_elf_nm() {
        let s = parse_nm(ELF_OK, Flavor::Elf);
        let get = |n: &str| s.iter().find(|x| x.name == n).unwrap().clone();
        assert_eq!(
            (get("wsp_shim_init").defined, get("wsp_shim_init").global),
            (true, true)
        );
        assert_eq!(
            (get("GOMP_parallel").defined, get("GOMP_parallel").global),
            (true, false)
        );
        // `w` is a weak *undefined* symbol in nm's alphabet; `W` would be defined.
        assert_eq!(
            (get("__gmon_start__").defined, get("__gmon_start__").global),
            (false, true)
        );
        assert_eq!((get("memcpy").defined, get("memcpy").global), (false, true));
    }

    #[test]
    fn a_clean_object_has_no_problems() {
        let s = parse_nm(ELF_OK, Flavor::Elf);
        assert_eq!(c_symbols(&s), set(&["wsp_shim_init", "wsp_shim_full"]));
        assert_eq!(problems(&s, &c_symbols(&s), true), Vec::<String>::new());
    }

    #[test]
    fn compiler_artefacts_are_not_the_shims_c_symbols() {
        let s = parse_nm("wsp_shim_init T 1 1\nDW.ref.__gxx_personality_v0 V 2 8\n_ZN3fooEv T 3 3\n.gomp_critical_user_ C 20 20\n", Flavor::Elf);
        assert_eq!(c_symbols(&s), set(&["wsp_shim_init"]));
        // ...and so, left global, they are problems.
        let p = problems(&s, &set(&["wsp_shim_init"]), true);
        assert!(
            p[0].contains("DW.ref.__gxx_personality_v0")
                && p[0].contains(".gomp_critical_user_")
                && p[0].contains("_ZN3fooEv"),
            "{p:?}"
        );
    }

    #[test]
    fn a_shim_global_without_the_prefix_is_a_problem() {
        assert!(shim_prefix_problems(&set(&["wsp_shim_init", "wsp_shim_x"])).is_empty());
        let p = shim_prefix_problems(&set(&["wsp_shim_init", "whisper_extra"]));
        assert!(p.len() == 1 && p[0].contains("whisper_extra"), "{p:?}");
    }

    #[test]
    fn an_extra_global_is_a_problem() {
        let s = parse_nm(
            "wsp_shim_init T 1 1\nGOMP_parallel T 2 2\nwhisper_free T 3 3\n",
            Flavor::Elf,
        );
        let p = problems(&s, &set(&["wsp_shim_init"]), true);
        assert!(
            p.iter()
                .any(|m| m.contains("GOMP_parallel") && m.contains("global")),
            "{p:?}"
        );
        assert!(p.iter().any(|m| m.contains("whisper_free")), "{p:?}");
    }

    #[test]
    fn a_missing_shim_symbol_is_a_problem() {
        let s = parse_nm("wsp_shim_init T 1 1\n", Flavor::Elf);
        let p = problems(&s, &set(&["wsp_shim_init", "wsp_shim_full"]), true);
        assert!(
            p.iter()
                .any(|m| m.contains("wsp_shim_full") && m.contains("missing")),
            "{p:?}"
        );
    }

    #[test]
    fn an_undefined_openmp_or_engine_symbol_is_a_problem() {
        // libomp (or the engine) was left out of the link: GOMP_* would be captured by whatever
        // the final link finds first.
        let s = parse_nm(
            "wsp_shim_init T 1 1\nGOMP_parallel U\n__kmpc_fork_call U\nggml_init U\n",
            Flavor::Elf,
        );
        let p = problems(&s, &set(&["wsp_shim_init"]), true);
        for n in ["GOMP_parallel", "__kmpc_fork_call", "ggml_init"] {
            assert!(p.iter().any(|m| m.contains(n)), "{n}: {p:?}");
        }
    }

    #[test]
    fn undefined_cxx_runtime_is_a_problem_only_when_it_should_be_embedded() {
        let text = "wsp_shim_init T 1 1\n_ZNSt6thread15_M_start_threadE U\n__cxa_throw U\n__gxx_personality_v0 U\n__cxa_atexit U\n_Znwm U\n";
        let s = parse_nm(text, Flavor::Elf);
        let p = problems(&s, &set(&["wsp_shim_init"]), true);
        for n in [
            "_ZNSt6thread15_M_start_threadE",
            "__cxa_throw",
            "__gxx_personality_v0",
            "_Znwm",
        ] {
            assert!(p.iter().any(|m| m.contains(n)), "{n}: {p:?}");
        }
        // `__cxa_atexit` is glibc's, not libstdc++'s.
        assert!(!p.iter().any(|m| m.contains("__cxa_atexit")), "{p:?}");
        // On macOS the system libc++ stays undefined by design.
        assert_eq!(
            problems(&s, &set(&["wsp_shim_init"]), false),
            Vec::<String>::new()
        );
    }

    #[test]
    fn common_symbols_get_real_definitions() {
        let text = "\
0000000000000020 (common) (alignment 2^5) private external .gomp_critical_user_
0000000000000020 (common) (alignment 2^3) external _.gomp_critical_user_.reduction.var
0000000000000010 (__DATA,__data) external _plain
                 (undefined) external _x
";
        let asm = common_definitions(&parse_nm(text, Flavor::MachO));
        assert_eq!(
            asm,
            ".globl \".gomp_critical_user_\"\n.zerofill __DATA,__bss,\".gomp_critical_user_\",32,5\n\
             .globl \"_.gomp_critical_user_.reduction.var\"\n.zerofill __DATA,__bss,\"_.gomp_critical_user_.reduction.var\",32,3\n"
        );
    }

    #[test]
    fn parses_macho_nm_and_strips_the_underscore() {
        let text = "\
0000000000000010 (__TEXT,__text) external _wsp_shim_init
0000000000000040 (__TEXT,__text) non-external _helper
0000000000000050 (__TEXT,__text) private external _hidden_but_global
0000000000000060 (__TEXT,__text) weak external __ZNSt3__16vectorIiE
                 (undefined) external __ZNSt3__16localeC1Ev
                 (undefined) external _GOMP_parallel
0000000000000070 (__TEXT,__text) non-external (was a private external) _kmp_x
libwsp.a[x.o]:
";
        let s = parse_nm(text, Flavor::MachO);
        assert_eq!(c_symbols(&s), set(&["wsp_shim_init", "hidden_but_global"]));
        let p = problems(&s, &set(&["wsp_shim_init"]), false);
        assert!(p.iter().any(|m| m.contains("hidden_but_global")), "{p:?}");
        assert!(p.iter().any(|m| m.contains("GOMP_parallel")), "{p:?}");
        assert!(!p.iter().any(|m| m.contains("kmp_x")), "{p:?}");
    }
    #[cfg(target_os = "linux")]
    mod real_objects {
        use super::super::*;
        use super::set;
        use std::process::Command;

        /// A miniature of the real inputs, built with the host's tools: a shim calling the
        /// engine, which calls an OpenMP entry point and a C++ runtime function.
        fn inputs(dir: &Path) -> Inputs {
            let src = |name: &str, code: &str| {
                let c = dir.join(format!("{name}.c"));
                fs::write(&c, code).unwrap();
                let o = dir.join(format!("{name}.o"));
                assert!(Command::new("cc")
                    .args(["-c", "-fPIC", "-o"])
                    .arg(&o)
                    .arg(&c)
                    .status()
                    .unwrap()
                    .success());
                o
            };
            let archive = |name: &str, objs: &[PathBuf]| {
                let a = dir.join(format!("lib{name}.a"));
                let _ = fs::remove_file(&a);
                assert!(Command::new("ar")
                    .arg("rcs")
                    .arg(&a)
                    .args(objs)
                    .status()
                    .unwrap()
                    .success());
                a
            };
            let shim = src(
                "shim",
                "int whisper_run(void); int wsp_shim_run(void){ return whisper_run(); }\n",
            );
            let engine = src("engine", "int GOMP_parallel(void); int _ZNSt3fooEv(void); int whisper_run(void){ return GOMP_parallel() + _ZNSt3fooEv(); }\n");
            let omp = src("omp", "int GOMP_parallel(void){ return 1; }\n");
            let cxx = src(
                "cxx",
                "int _ZNSt3fooEv(void){ return 2; }\nvoid __cxa_pure_virtual(void){}\n",
            );
            Inputs {
                shim: archive("shim", &[shim]),
                engine: vec![archive("engine", &[engine])],
                libomp: Some(archive("omp", &[omp])),
                runtime: vec![archive("cxx", &[cxx])],
            }
        }

        fn globals(archive: &Path) -> BTreeSet<String> {
            let o = Command::new("nm").arg("-P").arg(archive).output().unwrap();
            c_symbols(&parse_nm(&String::from_utf8_lossy(&o.stdout), Flavor::Elf))
        }

        #[test]
        fn the_shipped_link_leaves_only_the_shims_symbol_global() {
            let d = tempfile::tempdir().unwrap();
            let i = inputs(d.path());
            let l = partial_link(&i, Variant::Shipped, Flavor::Elf, &d.path().join("out")).unwrap();
            assert_eq!(l.problems, Vec::<String>::new());
            assert_eq!(globals(&l.archive), set(&["wsp_shim_run"]));
        }

        #[test]
        fn each_wrong_link_is_caught() {
            let d = tempfile::tempdir().unwrap();
            let i = inputs(d.path());
            let bad = |v: Variant, name: &str| {
                let l = partial_link(&i, v, Flavor::Elf, &d.path().join(name)).unwrap();
                l.problems.join("\n")
            };
            let p = bad(Variant::NoLocalize, "nolocalize");
            assert!(
                p.contains("GOMP_parallel") && p.contains("whisper_run"),
                "{p}"
            );
            let p = bad(Variant::NoLibomp, "nolibomp");
            assert!(
                p.contains("unresolved OpenMP") && p.contains("GOMP_parallel"),
                "{p}"
            );
            let p = bad(Variant::NoRuntime, "noruntime");
            assert!(
                p.contains("unresolved C++ runtime") && p.contains("_ZNSt3fooEv"),
                "{p}"
            );
        }

        #[test]
        fn inputs_survive_a_round_trip() {
            let d = tempfile::tempdir().unwrap();
            let i = inputs(d.path());
            assert_eq!(Inputs::from_text(&i.to_text()).unwrap(), i);
        }
    }
}
