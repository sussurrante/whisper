//! The core's own CPU self-check (ADR 0005): below the baseline it is `cpu_unsupported`,
//! decided in Rust before any ggml call, never a SIGILL.
use sussurrante_whisper_core::cpu::{arm_hwcap_has, check_with, missing_with};

// Linux's AT_HWCAP bits (arch/arm64/include/uapi/asm/hwcap.h), written out as literals.
const FPHP: u64 = 1 << 9;
const ASIMDHP: u64 = 1 << 10;
const ASIMDDP: u64 = 1 << 20;
const FP_AND_ASIMD_ONLY: u64 = 1 | (1 << 1); // fp, asimd: a Cortex-A72

#[test]
fn arm_hwcaps_map_to_the_baseline_features() {
    assert!(arm_hwcap_has(ASIMDDP, "dotprod"));
    assert!(!arm_hwcap_has(FP_AND_ASIMD_ONLY, "dotprod"));
    // The vector half-precision arithmetic ggml uses needs both fphp and asimdhp.
    assert!(arm_hwcap_has(FPHP | ASIMDHP, "fp16"));
    assert!(!arm_hwcap_has(FPHP, "fp16"));
    assert!(!arm_hwcap_has(ASIMDHP, "fp16"));
    assert!(!arm_hwcap_has(u64::MAX, "avx2"), "not an arm64 feature");
}

#[test]
fn a_hidden_feature_counts_as_missing_even_if_the_cpu_has_it() {
    let all = |_: &str| true;
    let target = &sussurrante_whisper_sys::isa::LINUX_X86_64;
    assert!(missing_with(target, None, all).is_empty());
    assert_eq!(
        missing_with(target, Some("avx2, fma"), all),
        ["avx2", "fma"]
    );
    // Hiding can only remove: an unknown name or a feature outside the baseline changes nothing.
    assert!(missing_with(target, Some("sve,,avx512f"), all).is_empty());
}

#[test]
fn below_the_baseline_is_cpu_unsupported_naming_the_features() {
    let target = &sussurrante_whisper_sys::isa::LINUX_X86_64;
    let e = check_with(target, None, |f| f != "avx2" && f != "bmi2").unwrap_err();
    assert_eq!(e.code, "cpu_unsupported");
    assert!(e.message.contains("avx2, bmi2"), "{}", e.message);
    assert!(e.message.contains("linux-x86_64-v3"), "{}", e.message);
    assert!(e.message.contains("`host`"), "VMs: suggest CPU type host");
    assert!(check_with(target, None, |_| true).is_ok());
}
