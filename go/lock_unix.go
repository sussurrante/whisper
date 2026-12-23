//go:build unix

package whisper

import (
	"context"
	"os"
	"syscall"
	"time"
)

// lockInstall takes the install's exclusive flock(2) on path (the PHP SDK's lock file), waiting
// for another installer and giving up when ctx ends. It is flock, never fcntl: the two do not
// exclude each other across SDKs otherwise. The kernel drops it on process death.
func lockInstall(ctx context.Context, path string) (func(), error) {
	f, err := os.OpenFile(path, os.O_RDWR|os.O_CREATE, 0o666)
	if err != nil {
		return nil, NewError(CacheUnusable, "cannot open the install lock "+path)
	}
	for {
		err := syscall.Flock(int(f.Fd()), syscall.LOCK_EX|syscall.LOCK_NB)
		if err == nil {
			return func() { syscall.Flock(int(f.Fd()), syscall.LOCK_UN); f.Close() }, nil
		}
		if err != syscall.EWOULDBLOCK && err != syscall.EINTR {
			f.Close()
			return nil, NewError(CacheUnusable, "cannot take the install lock "+path+": "+err.Error())
		}
		select {
		case <-ctx.Done():
			f.Close()
			return nil, ctxError(ctx.Err())
		case <-time.After(50 * time.Millisecond):
		}
	}
}

// descriptorPath names the open descriptor f on Linux (the load goes through it); elsewhere the path.
func descriptorPath(f *os.File, path string) string { return descriptorPathOS(f, path) }
