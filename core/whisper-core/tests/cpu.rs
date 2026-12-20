//! The core's own CPU self-check (ADR 0005): below the baseline it is `cpu_unsupported`,
//! decided in Rust before any ggml call, never a SIGILL.
use sussurrante_whisper_core::cpu::{arm_hwcap_has, check_with, missing_with, parse_hidden};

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
    assert!(missing_with(target, None, all).unwrap().is_empty());
    assert_eq!(
        missing_with(target, Some("avx2, fma"), all).unwrap(),
        ["avx2", "fma"]
    );
    // Hiding can only remove: a feature outside the baseline (but known) changes nothing.
    assert!(missing_with(target, Some("dotprod,,"), all)
        .unwrap()
        .is_empty());
}

#[test]
fn an_unknown_feature_name_in_the_hide_list_is_an_error_naming_it() {
    // A typo would otherwise hide nothing and let the test pass for the wrong reason.
    let e = parse_hidden("avx2,avx3").unwrap_err();
    assert!(
        e.contains("avx3") && e.contains("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES"),
        "{e}"
    );
    assert_eq!(parse_hidden(" avx2 , fma,, ").unwrap(), ["avx2", "fma"]);
    assert_eq!(parse_hidden("dotprod,fp16").unwrap(), ["dotprod", "fp16"]);
    assert!(parse_hidden("").unwrap().is_empty());
}

#[test]
fn a_refusal_caused_by_the_hide_variable_says_so() {
    let target = &sussurrante_whisper_sys::isa::LINUX_X86_64;
    let e = check_with(target, Some("avx2"), |_| true).unwrap_err();
    assert_eq!(e.code, "cpu_unsupported");
    assert!(
        e.message.contains("SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES"),
        "{}",
        e.message
    );
    // A real shortfall does not blame the variable.
    let e = check_with(target, None, |f| f != "avx2").unwrap_err();
    assert!(!e.message.contains("HIDE_CPU"), "{}", e.message);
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
