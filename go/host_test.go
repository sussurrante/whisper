package whisper_test

import "runtime"

func isLinux() bool  { return runtime.GOOS == "linux" }
func isDarwin() bool { return runtime.GOOS == "darwin" }
func isAMD64() bool  { return runtime.GOARCH == "amd64" }
func isARM64() bool  { return runtime.GOARCH == "arm64" }
