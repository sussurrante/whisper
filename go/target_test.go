package whisper

import (
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
)

const (
	x86Full = "processor : 0\nflags : fpu avx avx2 fma f16c bmi2 sse4_2\n\nprocessor : 1\nflags : fpu avx avx2 fma f16c bmi2\n"
	x86Old  = "processor : 0\nflags : fpu sse4_2 avx\n"
	armFull = "processor : 0\nFeatures : fp asimd asimddp fphp asimdhp\n"
	armOld  = "processor : 0\nFeatures : fp asimd\n"
)

func code(err error) Category {
	if e, ok := err.(*Error); ok {
		return e.Category
	}
	return ""
}

func TestResolveTargetByOSAndArchitecture(t *testing.T) {
	cases := []struct {
		os, arch, cpuinfo, want string
	}{
		{"linux", "x86_64", x86Full, "linux-x86_64-v3"},
		{"linux", "aarch64", armFull, "linux-arm64-v8.2"},
		// Every Apple Silicon Mac meets the baseline: no check, whatever the (absent) cpuinfo says.
		{"macos", "aarch64", "", "macos-arm64"},
	}
	for _, c := range cases {
		got, err := resolveTarget(hostFacts{os: c.os, arch: c.arch, libc: "glibc", glibc: "2.31", cpuinfo: c.cpuinfo})
		if err != nil || got.id != c.want {
			t.Errorf("%s/%s: %v, %v", c.os, c.arch, got.id, err)
		}
	}
}

func TestAHostWithNoTargetIsPlatformUnsupported(t *testing.T) {
	for _, f := range []hostFacts{
		{os: "windows", arch: "x86_64"},
		{os: "linux", arch: "riscv64"},
		{os: "macos", arch: "x86_64"},
		{os: "linux", arch: "x86_64", libc: "musl"},
		{os: "linux", arch: "x86_64", libc: "glibc", glibc: "2.17", cpuinfo: x86Full},
	} {
		if _, err := resolveTarget(f); code(err) != PlatformUnsupported {
			t.Errorf("%+v: %v", f, err)
		}
	}
}

func TestACpuBelowTheBaselineIsCpuUnsupportedNamingTheMissingFeatures(t *testing.T) {
	_, err := resolveTarget(hostFacts{os: "linux", arch: "x86_64", libc: "glibc", glibc: "2.35", cpuinfo: x86Old})
	if code(err) != CpuUnsupported || !strings.Contains(err.Error(), "avx2, fma, f16c, bmi2") {
		t.Errorf("x86: %v", err)
	}
	_, err = resolveTarget(hostFacts{os: "linux", arch: "aarch64", libc: "glibc", cpuinfo: armOld})
	if code(err) != CpuUnsupported || !strings.Contains(err.Error(), "dotprod, fp16") {
		t.Errorf("arm: %v", err)
	}
}

func TestAFeatureEveryProcessorMustHave(t *testing.T) {
	// A hybrid CPU runs the code on any core: one processor without avx2 is a CPU without it.
	cpuinfo := x86Full + "\nprocessor : 2\nflags : fpu avx fma f16c bmi2\n"
	_, err := resolveTarget(hostFacts{os: "linux", arch: "x86_64", libc: "glibc", cpuinfo: cpuinfo})
	if code(err) != CpuUnsupported {
		t.Errorf("%v", err)
	}
}

func TestNoFeatureListMeansTheCoreChecksItself(t *testing.T) {
	// A sandbox without /proc/cpuinfo: nothing to check here, and nothing guessed.
	got, err := resolveTarget(hostFacts{os: "linux", arch: "x86_64", libc: "glibc", cpuinfo: ""})
	if err != nil || got.id != "linux-x86_64-v3" {
		t.Errorf("%v %v", got.id, err)
	}
}

func TestHiddenFeaturesAreTreatedAsMissingAndATypoIsRefused(t *testing.T) {
	f := hostFacts{os: "linux", arch: "x86_64", libc: "glibc", cpuinfo: x86Full, hide: "avx2, bmi2"}
	_, err := resolveTarget(f)
	if code(err) != CpuUnsupported || !strings.Contains(err.Error(), "avx2, bmi2") {
		t.Errorf("%v", err)
	}
	f.hide = "avx3"
	if _, err := resolveTarget(f); code(err) != Internal {
		t.Errorf("a typo must not hide nothing: %v", err)
	}
	// Hiding works without a readable feature list too (the test hook is for CI hosts).
	f = hostFacts{os: "linux", arch: "x86_64", libc: "glibc", hide: "fma"}
	if _, err := resolveTarget(f); code(err) != CpuUnsupported {
		t.Errorf("%v", err)
	}
}

func TestLibcFromMaps(t *testing.T) {
	if libcFromMaps("7f00 r-xp /usr/lib/libc.so.6\n") != "glibc" {
		t.Error("glibc")
	}
	if libcFromMaps("7f00 r-xp /lib/ld-musl-x86_64.so.1\n") != "musl" {
		t.Error("musl loader")
	}
	// A path that merely says musl is not a C library.
	if libcFromMaps("7f00 r-xp /opt/musl-app/bin/app\n") != "glibc" {
		t.Error("a path is not a libc")
	}
}

// The table is core/whisper-sys/src/isa.rs: this fails when the two differ.
func TestTheTargetTableIsTheCoresISATable(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "core", "whisper-sys", "src", "isa.rs"))
	if err != nil {
		t.Skipf("core/ is not next to the module: %v", err)
	}
	blocks := regexp.MustCompile(`(?s)id: "([^"]+)",\s*os: "([^"]+)",\s*arch: "([^"]+)",\s*(?://[^\n]*\s*)*features: &\[([^\]]*)\]`).FindAllStringSubmatch(string(raw), -1)
	if len(blocks) != len(allTargets) {
		t.Fatalf("isa.rs has %d targets, the package %d", len(blocks), len(allTargets))
	}
	for i, b := range blocks {
		want := allTargets[i]
		var features []string
		for _, f := range regexp.MustCompile(`"([^"]+)"`).FindAllStringSubmatch(b[4], -1) {
			features = append(features, f[1])
		}
		if b[1] != want.id || b[2] != want.os || b[3] != want.arch || strings.Join(features, ",") != strings.Join(want.features, ",") {
			t.Errorf("isa.rs says %v, the package %+v", b[1:], want)
		}
	}
}
