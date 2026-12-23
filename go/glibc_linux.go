//go:build linux

package whisper

import "github.com/ebitengine/purego"

// glibcVersion asks the C library already mapped into this process (libc.so.6 is loaded or
// resolvable on a glibc host; dlopen of an already-loaded library runs no initialiser of ours) for
// its version, or "" when it cannot be asked (then there is no floor check).
func glibcVersion() (version string) {
	defer func() {
		if recover() != nil {
			version = ""
		}
	}()
	h, err := purego.Dlopen("libc.so.6", purego.RTLD_NOW|purego.RTLD_GLOBAL)
	if err != nil {
		return ""
	}
	var gnuGetLibcVersion func() string
	purego.RegisterLibFunc(&gnuGetLibcVersion, h, "gnu_get_libc_version")
	return gnuGetLibcVersion()
}
