//go:build !unix

package whisper

import (
	"context"
	"os"
)

// There is no install on a host without flock: it has no Native core either (platform_unsupported
// is raised first), so this only keeps the package compiling there.
func lockInstall(ctx context.Context, path string) (func(), error) {
	return nil, NewError(PlatformUnsupported, "the Native core is not built for this operating system")
}

func descriptorPath(f *os.File, path string) string { return path }

func flockExclusive(ctx context.Context, f *os.File, what string) error {
	return NewError(PlatformUnsupported, "model locking is not available on this operating system")
}

func funlock(f *os.File) {}
