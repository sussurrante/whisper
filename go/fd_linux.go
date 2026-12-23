//go:build linux

package whisper

import (
	"fmt"
	"os"
)

func descriptorPathOS(f *os.File, path string) string {
	p := fmt.Sprintf("/proc/self/fd/%d", f.Fd())
	if _, err := os.Stat(p); err != nil {
		return path
	}
	return p
}
