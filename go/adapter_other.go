//go:build !(linux || darwin)

package whisper

import (
	"os"
	"unsafe"
)

// A host with no Native core: everything compiles, and fails with platform_unsupported before any
// native call (hostTarget refuses first, so these are never reached).
type ffiLib struct{}

func openLibrary(path, loadPath string, f *os.File) (*ffiLib, error) {
	return nil, NewError(PlatformUnsupported, "the Native core is not built for this operating system")
}
func (l *ffiLib) coreVersion() (string, error) {
	return "", NewError(PlatformUnsupported, "no Native core here")
}
func (l *ffiLib) loadModel(string) (unsafe.Pointer, error) {
	return nil, NewError(PlatformUnsupported, "no Native core here")
}
func (l *ffiLib) freeModel(unsafe.Pointer) {}
func (l *ffiLib) transcribe(unsafe.Pointer, Audio, string, string, *abortJob) (string, error) {
	return "", NewError(PlatformUnsupported, "no Native core here")
}

func newAbortJob() *abortJob { return &abortJob{} }
func (j *abortJob) done()    {}
