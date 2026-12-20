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

/// The baseline features the CPU lacks or that `hide` removes.
pub fn missing_with(
    target: &Target,
    hide: Option<&str>,
    has: impl Fn(&str) -> bool,
) -> Vec<&'static str> {
    let hidden: Vec<&str> = hide
        .map(|h| {
            h.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    isa::missing(target, |f| has(f) && !hidden.contains(&f))
}

pub fn unsupported(target: &Target, missing: &[&str]) -> Error {
    Error::new(
        "cpu_unsupported",
        format!(
            "this CPU lacks {} of the {} baseline ({}); a virtual machine needs CPU type `host` \
             (not a generic model)",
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
    let m = missing_with(target, hide, has);
    if m.is_empty() {
        Ok(())
    } else {
        Err(unsupported(target, &m))
    }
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

/// Every Apple Silicon Mac that runs macOS 11 has the baseline (ADR 0005): a no-op.
#[cfg(all(target_arch = "aarch64", target_os = "macos"))]
fn host_has(_feature: &str) -> bool {
    true
}

pub fn missing_features() -> Vec<&'static str> {
    missing_with(
        host_target(),
        std::env::var(HIDE_ENV).ok().as_deref(),
        host_has,
    )
}

/// `Err(cpu_unsupported)` when the CPU is below this build's baseline.
pub fn check() -> Result<(), Error> {
    let m = missing_features();
    if m.is_empty() {
        Ok(())
    } else {
        Err(unsupported(host_target(), &m))
    }
}
