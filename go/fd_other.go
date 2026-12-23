//go:build unix && !linux

package whisper

import "os"

func descriptorPathOS(f *os.File, path string) string { return path }
