//! The ISA baseline of each v1 target (ADR 0005): one explicit list of features per target.
//! `build.rs` includes this file (`#[path]`), so the compiler flags, the core's self-check and
//! what `info` reports all come from the same table. "x86-64-v3" is only a label.

/// One v1 target and its ISA baseline.
#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    /// The key goldens, core archives and `info` use.
    pub id: &'static str,
    /// `CARGO_CFG_TARGET_OS` / `CARGO_CFG_TARGET_ARCH` values.
    pub os: &'static str,
    pub arch: &'static str,
    /// The features the CPU must have, by the names the core's self-check knows.
    pub features: &'static [&'static str],
    /// The `-march` value ggml is compiled with (arm64). x86-64 has none: ggml takes the
    /// features one by one, because `-march=x86-64-v3` would allow more than this list.
    pub compiler_arch: Option<&'static str>,
}

pub const LINUX_X86_64: Target = Target {
    id: "linux-x86_64-v3",
    os: "linux",
    arch: "x86_64",
    features: &["avx", "avx2", "fma", "f16c", "bmi2"],
    compiler_arch: None,
};

pub const LINUX_ARM64: Target = Target {
    id: "linux-arm64-v8.2",
    os: "linux",
    arch: "aarch64",
    // Linux hwcaps: `asimddp` is dotprod; fp16 needs `fphp` and `asimdhp`.
    features: &["dotprod", "fp16"],
    compiler_arch: Some("armv8.2-a+dotprod+fp16"),
};

/// Compiled at the same explicit arm64 baseline as Linux arm64, which every Apple Silicon
/// Mac meets; the check is therefore a no-op there.
pub const MACOS_ARM64: Target = Target {
    id: "macos-arm64",
    os: "macos",
    arch: "aarch64",
    features: &["dotprod", "fp16"],
    compiler_arch: Some("armv8.2-a+dotprod+fp16"),
};

pub const TARGETS: [Target; 3] = [LINUX_X86_64, LINUX_ARM64, MACOS_ARM64];

/// The target for an OS and architecture, or `None`: `platform_unsupported`.
pub fn target_for(os: &str, arch: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.os == os && t.arch == arch)
}

/// The required features the CPU lacks, in the list's order.
pub fn missing(target: &Target, has: impl Fn(&str) -> bool) -> Vec<&'static str> {
    target
        .features
        .iter()
        .copied()
        .filter(|f| !has(f))
        .collect()
}
