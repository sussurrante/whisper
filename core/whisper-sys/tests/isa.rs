//! The per-target ISA baseline (ADR 0005): one explicit feature list per target, which drives
//! the compiler flags, the core's self-check and what `info` reports.
use sussurrante_whisper_sys::isa::{
    missing, target_for, LINUX_ARM64, LINUX_X86_64, MACOS_ARM64, TARGETS,
};

#[test]
fn x86_64_is_the_explicit_list_not_the_v3_label() {
    // BMI1, LZCNT and MOVBE belong to -march=x86-64-v3 but not to this baseline.
    assert_eq!(LINUX_X86_64.id, "linux-x86_64-v3");
    assert_eq!(
        LINUX_X86_64.features,
        ["avx", "avx2", "fma", "f16c", "bmi2"]
    );
    assert_eq!(LINUX_X86_64.compiler_arch, None);
}

#[test]
fn arm64_targets_are_armv8_2_with_dotprod_and_fp16() {
    assert_eq!(LINUX_ARM64.id, "linux-arm64-v8.2");
    assert_eq!(MACOS_ARM64.id, "macos-arm64");
    for t in [LINUX_ARM64, MACOS_ARM64] {
        assert_eq!(t.features, ["dotprod", "fp16"]);
        assert_eq!(t.compiler_arch, Some("armv8.2-a+dotprod+fp16"));
    }
}

#[test]
fn targets_are_found_by_os_and_architecture() {
    assert_eq!(target_for("linux", "x86_64"), Some(&LINUX_X86_64));
    assert_eq!(target_for("linux", "aarch64"), Some(&LINUX_ARM64));
    assert_eq!(target_for("macos", "aarch64"), Some(&MACOS_ARM64));
    assert_eq!(
        target_for("macos", "x86_64"),
        None,
        "Intel Macs are unsupported"
    );
    assert_eq!(target_for("windows", "x86_64"), None);
    assert_eq!(target_for("linux", "riscv64"), None);
    let ids: Vec<_> = TARGETS.iter().map(|t| t.id).collect();
    assert_eq!(ids, ["linux-x86_64-v3", "linux-arm64-v8.2", "macos-arm64"]);
}

#[test]
fn missing_names_every_required_feature_the_cpu_lacks_in_list_order() {
    let has = |f: &str| matches!(f, "avx" | "fma");
    assert_eq!(missing(&LINUX_X86_64, has), ["avx2", "f16c", "bmi2"]);
    assert!(missing(&LINUX_X86_64, |_| true).is_empty());
    assert_eq!(missing(&LINUX_ARM64, |_| false), ["dotprod", "fp16"]);
}
