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
	if err := flockExclusive(ctx, f, "the install lock "+path); err != nil {
		f.Close()
		return nil, err
	}
	return func() { syscall.Flock(int(f.Fd()), syscall.LOCK_UN); f.Close() }, nil
}

// flockExclusive takes the exclusive flock(2) on f (never fcntl: PHP's flock() and Rust's std lock are
// flock, and only the same kind excludes), polling so that ctx can end the wait. what names the lock
// in a message.
func flockExclusive(ctx context.Context, f *os.File, what string) error {
	for {
		err := syscall.Flock(int(f.Fd()), syscall.LOCK_EX|syscall.LOCK_NB)
		if err == nil {
			return nil
		}
		if err != syscall.EWOULDBLOCK && err != syscall.EINTR {
			return NewError(CacheUnusable, "cannot take "+what+": "+err.Error())
		}
		select {
		case <-ctx.Done():
			return ctxError(ctx.Err())
		case <-time.After(50 * time.Millisecond):
		}
	}
}

// funlock drops f's lock; closing f does too.
func funlock(f *os.File) { syscall.Flock(int(f.Fd()), syscall.LOCK_UN) }

// descriptorPath names the open descriptor f on Linux (the load goes through it); elsewhere the path.
func descriptorPath(f *os.File, path string) string { return descriptorPathOS(f, path) }
