//! The core's own CPU self-check (ADR 0005). ggml is compiled at the target's ISA baseline, so
//! a CPU below it dies with SIGILL at the first ggml call, `info` included. This runs in Rust
//! (not compiled at the baseline) before any ggml call and turns that into `cpu_unsupported`.
use crate::error::Error;
use sussurrante_whisper_sys::isa::{self, Target};

/// This build's target. A build for any other OS/architecture fails in `build.rs`.
pub fn host_target() -> &'static Target {
    isa::target_for(std::env::consts::OS, std::env::consts::ARCH)
        .expect("build.rs refuses a platform with no target")
}

/// Setting this to a comma-separated list of baseline feature names makes the core treat the
/// CPU as lacking them. It can only remove features, so it is safe in production; it lets a
/// test exercise the refusal on a CPU that meets the baseline.
pub const HIDE_ENV: &str = "SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES";

/// Linux `AT_HWCAP` on arm64: `dotprod` is `asimddp` (bit 20); `fp16` is vector half-precision
/// arithmetic, which needs `fphp` (bit 9) and `asimdhp` (bit 10).
pub fn arm_hwcap_has(hwcap: u64, feature: &str) -> bool {
    const FPHP: u64 = 1 << 9;
    const ASIMDHP: u64 = 1 << 10;
    const ASIMDDP: u64 = 1 << 20;
    match feature {
        "dotprod" => hwcap & ASIMDDP != 0,
        "fp16" => hwcap & (FPHP | ASIMDHP) == (FPHP | ASIMDHP),
        _ => false,
    }
}

/// The feature names the hide list may use: those of any target's baseline.
fn known_features() -> Vec<&'static str> {
    isa::TARGETS
        .iter()
        .flat_map(|t| t.features.iter().copied())
        .collect()
}

/// The names in a `HIDE_ENV` value. A name of another target's baseline is accepted and has no
/// effect on this one (so one value can serve a test matrix); only a name no target has is an error (a typo would hide nothing and let a test pass for
/// the wrong reason).
pub fn parse_hidden(value: &str) -> Result<Vec<&str>, String> {
    let known = known_features();
    let names: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    for n in &names {
        if !known.contains(n) {
            return Err(format!(
                "{HIDE_ENV}: unknown feature `{n}` (known: {})",
                known.join(", ")
            ));
        }
    }
    Ok(names)
}

/// The baseline features the CPU lacks or that `hide` removes.
pub fn missing_with(
    target: &Target,
    hide: Option<&str>,
    has: impl Fn(&str) -> bool,
) -> Result<Vec<&'static str>, String> {
    let hidden = hide.map(parse_hidden).transpose()?.unwrap_or_default();
    Ok(isa::missing(target, |f| has(f) && !hidden.contains(&f)))
}

pub fn unsupported(target: &Target, missing: &[&str], hidden_by_env: &[&str]) -> Error {
    let cause = if hidden_by_env.is_empty() {
        String::new()
    } else {
        format!(" ({HIDE_ENV} hides: {})", hidden_by_env.join(", "))
    };
    Error::new(
        "cpu_unsupported",
        format!(
            "this CPU lacks {} of the {} baseline ({}){cause}; a virtual machine needs CPU type \
             `host` (not a generic model)",
            missing.join(", "),
            target.id,
            target.features.join(", ")
        ),
    )
}

pub fn check_with(
    target: &Target,
    hide: Option<&str>,
    has: impl Fn(&str) -> bool,
) -> Result<(), Error> {
    let misconfigured = |e: String| Error::new("internal", e);
    let m = missing_with(target, hide, &has).map_err(misconfigured)?;
    if m.is_empty() {
        return Ok(());
    }
    // Which of them the CPU really lacks, and which only the variable removes.
    let real = missing_with(target, None, &has).map_err(misconfigured)?;
    let hidden: Vec<&str> = m.iter().copied().filter(|f| !real.contains(f)).collect();
    Err(unsupported(target, &m, &hidden))
}

/// Whether the running CPU has a baseline feature.
#[cfg(target_arch = "x86_64")]
fn host_has(feature: &str) -> bool {
    match feature {
        "avx" => is_x86_feature_detected!("avx"),
        "avx2" => is_x86_feature_detected!("avx2"),
        "fma" => is_x86_feature_detected!("fma"),
        "f16c" => is_x86_feature_detected!("f16c"),
        "bmi2" => is_x86_feature_detected!("bmi2"),
        _ => false,
    }
}

#[cfg(all(target_arch = "aarch64", target_os = "linux"))]
fn host_has(feature: &str) -> bool {
    arm_hwcap_has(unsafe { libc::getauxval(libc::AT_HWCAP) } as u64, feature)
}

/// `sysctlbyname("hw.optional.arm.FEAT_*")`. Every Apple Silicon Mac has the baseline, and the
/// older macOS releases don't publish these keys at all: an absent key counts as present, a key
/// that reads 0 as missing.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn host_has(feature: &str) -> bool {
    let key = match feature {
        "dotprod" => c"hw.optional.arm.FEAT_DotProd",
        "fp16" => c"hw.optional.arm.FEAT_FP16",
        _ => return false,
    };
    let mut value: libc::c_int = 0;
    let mut len = std::mem::size_of::<libc::c_int>();
    let rc = unsafe {
        libc::sysctlbyname(
            key.as_ptr(),
            (&mut value as *mut libc::c_int).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    rc != 0 || value != 0
}

/// The baseline features missing on this CPU (with the hide list applied), or the hide list's
/// error.
pub fn missing_features() -> Result<Vec<&'static str>, String> {
    missing_with(
        host_target(),
        std::env::var(HIDE_ENV).ok().as_deref(),
        host_has,
    )
}

/// `Err(cpu_unsupported)` when the CPU is below this build's baseline.
pub fn check() -> Result<(), Error> {
    check_with(
        host_target(),
        std::env::var(HIDE_ENV).ok().as_deref(),
        host_has,
    )
}
