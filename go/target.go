package whisper

import (
	"fmt"
	"os"
	"regexp"
	"runtime"
	"strings"
)

// glibcFloor is the glibc floor of the Linux builds (ADR 0005, manylinux_2_28).
const glibcFloor = "2.28"

// target is one OS, CPU architecture and ISA baseline the Native core is built for (ADR 0005). It is
// resolved from the host in plain Go before anything is opened or loaded, so a host with no target is
// platform_unsupported and a CPU below the baseline cpu_unsupported, instead of a loader failure or a
// SIGILL. The table is core/whisper-sys/src/isa.rs; a test fails when the two differ.
type target struct {
	id       string
	os       string
	arch     string
	features []string
}

var allTargets = []target{
	{"linux-x86_64-v3", "linux", "x86_64", []string{"avx", "avx2", "fma", "f16c", "bmi2"}},
	{"linux-arm64-v8.2", "linux", "aarch64", []string{"dotprod", "fp16"}},
	{"macos-arm64", "macos", "aarch64", []string{"dotprod", "fp16"}},
}

// hostFacts is what resolveTarget decides from, so a test can pretend to be another host.
type hostFacts struct {
	os      string // "linux", "macos" or another GOOS
	arch    string // "x86_64", "aarch64" or another
	libc    string // "glibc", "musl" or "" (not Linux, or unknown)
	glibc   string // the glibc's version when known
	cpuinfo string // the text of /proc/cpuinfo (Linux only)
	hide    string // SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES
}

const hideEnv = "SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES"

func targetIDs() string {
	ids := make([]string, len(allTargets))
	for i, t := range allTargets {
		ids[i] = t.id
	}
	return strings.Join(ids, ", ")
}

func resolveTarget(f hostFacts) (target, error) {
	var found *target
	for i, t := range allTargets {
		if t.os == f.os && t.arch == f.arch {
			found = &allTargets[i]
		}
	}
	if found == nil {
		return target{}, NewError(PlatformUnsupported, fmt.Sprintf("no Native core is built for %s on %s (v1 targets: %s)", f.os, f.arch, targetIDs()))
	}
	if found.os == "linux" {
		if f.libc == "musl" {
			return target{}, NewError(PlatformUnsupported, "the Native core needs glibc "+glibcFloor+" or newer; this host uses musl (Alpine is not supported)")
		}
		if f.glibc != "" && versionLess(f.glibc, glibcFloor) {
			return target{}, NewError(PlatformUnsupported, "the Native core needs glibc "+glibcFloor+" or newer; this host has glibc "+f.glibc)
		}
		// Where /proc/cpuinfo has no feature list (a sandbox), there is nothing to check here: the
		// Native core checks the CPU itself before any ggml call and reports cpu_unsupported
		// through the load (ADR 0005). It is not guessed.
		readable := hasFeatureList(f.arch, f.cpuinfo)
		hidden, err := hiddenFeatures(f.hide)
		if err != nil {
			return target{}, err
		}
		var missing []string
		for _, feature := range found.features {
			if contains(hidden, feature) || (readable && !cpuHas(f.arch, f.cpuinfo, feature)) {
				missing = append(missing, feature)
			}
		}
		if len(missing) > 0 {
			return target{}, NewError(CpuUnsupported, "this CPU lacks "+strings.Join(missing, ", ")+" of the "+found.id+" baseline ("+strings.Join(found.features, ", ")+"); a virtual machine needs CPU type `host`, not a generic model")
		}
	}
	// macOS arm64: every Apple Silicon Mac meets the baseline (ADR 0005), so there is no check.
	return *found, nil
}

// hiddenFeatures reads SUSSURRANTE_WHISPER_HIDE_CPU_FEATURES, the core's own test hook (ADR 0005): a
// comma-separated list of baseline feature names the host is treated as lacking. A name no target
// has is an error, because a typo would hide nothing and a test would pass for the wrong reason.
func hiddenFeatures(hide string) ([]string, error) {
	var names, known []string
	for _, n := range strings.Split(hide, ",") {
		if n = strings.TrimSpace(n); n != "" {
			names = append(names, n)
		}
	}
	for _, t := range allTargets {
		known = append(known, t.features...)
	}
	for _, n := range names {
		if !contains(known, n) {
			return nil, NewError(Internal, hideEnv+": unknown feature '"+n+"' (known: "+strings.Join(uniq(known), ", ")+")")
		}
	}
	return names, nil
}

func hasFeatureList(arch, cpuinfo string) bool {
	return featureLine(arch).MatchString(cpuinfo)
}

func featureLine(arch string) *regexp.Regexp {
	key := "Features"
	if arch == "x86_64" {
		key = "flags"
	}
	return regexp.MustCompile(`(?m)^` + key + `\s*:\s*(.*)$`)
}

// cpuHas is true when every processor lists the feature (a big.LITTLE or hybrid CPU runs the code
// on any core). No processor lines at all means the list could not be read.
func cpuHas(arch, cpuinfo, feature string) bool {
	lists := featureLine(arch).FindAllStringSubmatch(cpuinfo, -1)
	if len(lists) == 0 {
		return false
	}
	names := []string{feature}
	switch feature {
	case "dotprod":
		names = []string{"asimddp"}
	case "fp16":
		names = []string{"fphp", "asimdhp"}
	}
	for _, l := range lists {
		have := strings.Fields(l[1])
		for _, n := range names {
			if !contains(have, n) {
				return false
			}
		}
	}
	return true
}

var muslMap = regexp.MustCompile(`/(?:ld-musl-|libc\.musl-)[^/\s]*\.so`)

// libcFromMaps is "musl" when a loader or libc of musl's is mapped into this process, else "glibc".
// Only those file names count: a path such as /opt/musl-app/bin/app says nothing about the C library.
func libcFromMaps(maps string) string {
	if muslMap.MatchString(maps) {
		return "musl"
	}
	return "glibc"
}

// currentHost reads the facts of the host this process runs on.
func currentHost() hostFacts {
	f := hostFacts{os: runtime.GOOS, hide: os.Getenv(hideEnv)}
	switch runtime.GOOS {
	case "darwin":
		f.os = "macos"
	}
	switch runtime.GOARCH {
	case "amd64":
		f.arch = "x86_64"
	case "arm64":
		f.arch = "aarch64"
	default:
		f.arch = runtime.GOARCH
	}
	if f.os == "linux" {
		if b, err := os.ReadFile("/proc/cpuinfo"); err == nil {
			f.cpuinfo = string(b)
		}
		f.libc = "glibc"
		if b, err := os.ReadFile("/proc/self/maps"); err == nil {
			f.libc = libcFromMaps(string(b))
		}
		if f.libc == "glibc" {
			f.glibc = glibcVersion()
		}
	}
	return f
}

func hostTarget() (target, error) { return resolveTarget(currentHost()) }

// versionLess compares dotted numeric versions.
func versionLess(a, b string) bool {
	pa, pb := strings.Split(a, "."), strings.Split(b, ".")
	for i := 0; i < len(pa) || i < len(pb); i++ {
		var x, y int
		if i < len(pa) {
			fmt.Sscanf(pa[i], "%d", &x)
		}
		if i < len(pb) {
			fmt.Sscanf(pb[i], "%d", &y)
		}
		if x != y {
			return x < y
		}
	}
	return false
}

func contains(list []string, s string) bool {
	for _, x := range list {
		if x == s {
			return true
		}
	}
	return false
}

func uniq(list []string) []string {
	var out []string
	for _, s := range list {
		if !contains(out, s) {
			out = append(out, s)
		}
	}
	return out
}
