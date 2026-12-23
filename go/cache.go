package whisper

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"syscall"
)

// The Model cache (ADR 0003): <root>/models/<id>/<sha256>.bin, a download in progress beside it as
// <sha256>.bin.part, and the per-model lock, an exclusive flock(2) on <sha256>.lock there: the same file
// and the same kind of lock the PHP SDK and the Rust crate take, so no two of them write one model at
// once.

func modelDir(root, id string) string { return filepath.Join(root, "models", id) }

// isRegular is true for a regular file that is not a symlink: the cache has no symlinks, so one is no
// entry.
func isRegular(path string) bool {
	st, err := os.Lstat(path)
	return err == nil && st.Mode().IsRegular()
}

func isDir(path string) bool {
	st, err := os.Lstat(path)
	return err == nil && st.IsDir()
}

type lockState int

const (
	lockHeld     lockState = iota
	lockNoDir              // there is no such model directory (and none was to be made)
	lockReadOnly           // the lock file cannot be opened for writing, and the caller can do without
)

// modelLock is a held per-model lock. Closing the file releases it, and the kernel drops it if the
// process dies; a leftover .lock file is harmless.
type modelLock struct{ f *os.File }

func (l *modelLock) release() {
	if l != nil && l.f != nil {
		funlock(l.f)
		l.f.Close()
	}
}

// lockModel takes the exclusive flock on <dir>/<sha256>.lock, making the model directory first when
// create is set. A wait ends with ctx. The directory can vanish between making it and opening the lock
// (a prune removing empty directories), so that step is retried. With optional (verify and prune, which
// also have to work on a read-only cache) a lock file that cannot be opened for writing is lockReadOnly
// instead of an error.
func (w *Whisper) lockModel(ctx context.Context, root, id, sha256 string, create, optional bool) (*modelLock, lockState, error) {
	var last error
	for range 5 {
		dir := modelDir(root, id)
		if create {
			if err := os.MkdirAll(dir, 0o777); err != nil {
				return nil, 0, NewError(CacheUnusable, fmt.Sprintf("cannot create %s (%v; is the cache root a file, or not writable?): pass another WithCacheDir or set %s", dir, err, cacheEnv))
			}
		}
		if !isDir(dir) {
			return nil, lockNoDir, nil
		}
		path := filepath.Join(dir, sha256+".lock")
		// Created, never truncated, as PHP's fopen($path, 'c').
		f, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE, 0o666)
		if err != nil {
			if optional && (errors.Is(err, syscall.EACCES) || errors.Is(err, syscall.EPERM) || errors.Is(err, syscall.EROFS)) {
				return nil, lockReadOnly, nil
			}
			last = err
			continue
		}
		if err := flockExclusive(ctx, f, "the model lock "+path); err != nil {
			f.Close()
			return nil, 0, err
		}
		if isDir(dir) {
			return &modelLock{f: f}, lockHeld, nil
		}
		funlock(f)
		f.Close()
	}
	why := "the directory kept vanishing"
	if last != nil {
		why = last.Error()
	}
	return nil, 0, NewError(CacheUnusable, fmt.Sprintf("cannot open the lock file in %s (%s): pass another WithCacheDir or set %s", modelDir(root, id), why, cacheEnv))
}
