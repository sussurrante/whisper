package whisper

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"maps"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"syscall"
	"time"
)

// The Native core install (ADR 0006): resolve the host's target, fetch the pinned shared archive,
// verify it, unpack it to <cache>/core/<version>/<target>/, and verify the pinned files again before
// every load. Executable code in a writable directory gets no presence-means-verified rule (unlike a
// model, ADR 0003): a replaced library can report any version, so the files are re-hashed against the
// pin before every dlopen. The window between the check and the load is closed on Linux by loading the
// descriptor the file was hashed through (see verifiedLibrary); nothing is ever fetched during a
// transcription. The layout and the names (lock file, scratch names, modes) are the PHP SDK's, so the
// two SDKs install into, sweep and verify each other's directory.

// CoreState is what Status says about the Native core on this host.
type CoreState string

const (
	// CoreInstalled: every pinned file is there and matches the pin.
	CoreInstalled CoreState = "installed"
	// CoreMissing: the core is not installed here; Install puts it there.
	CoreMissing CoreState = "missing"
	// CoreCorrupt: a file is there and is not what the pin says (replaced, damaged or not a regular file).
	CoreCorrupt CoreState = "verification_failed"
	// CoreUnsupported: this host has no Native core (an unsupported platform, or a CPU below the baseline).
	CoreUnsupported CoreState = "unsupported"
	// CoreUnpinned: this module carries no pin file (a development checkout).
	CoreUnpinned CoreState = "unpinned"
)

// CoreStatus is what Status reports. It is never an error: what a load would fail with is in Err.
type CoreStatus struct {
	State CoreState
	// Version is the Native core version this module pins; "" when it carries no pin.
	Version string
	// Target is the host's target; "" when the host has none.
	Target string
	// Directory is where the core is, or would be installed (the override directory when one is set).
	Directory string
	// Err is the error a load would fail with in this state (a *Error); nil when installed.
	Err error
}

// Core is the Native core install of a Whisper.
type Core struct{ w *Whisper }

// Status says whether a verified Native core is installed for this host, without side effects: it
// hashes the pinned files and touches nothing.
func (c *Core) Status() CoreStatus {
	p, err := loadPin()
	if err != nil {
		return CoreStatus{State: CoreUnpinned, Err: err}
	}
	t, err := hostTarget()
	if err != nil {
		return CoreStatus{State: CoreUnsupported, Version: p.coreVersion, Err: err}
	}
	dir, err := c.w.coreDirectory(p, t)
	if err != nil {
		return CoreStatus{State: CoreCorrupt, Version: p.coreVersion, Target: t.id, Err: err}
	}
	st := CoreStatus{Version: p.coreVersion, Target: t.id, Directory: dir}
	pinned, err := p.forTarget(t.id)
	if err == nil {
		for _, name := range sortedKeys(pinned.files) {
			if err = c.w.verifyFile(dir, name, pinned); err != nil {
				break
			}
		}
	}
	if err != nil {
		st.Err = err
		switch {
		case errors.Is(err, CoreNotInstalled):
			st.State = CoreMissing
		case errors.Is(err, PlatformUnsupported):
			st.State = CoreUnsupported
		default:
			st.State = CoreCorrupt
		}
		return st
	}
	st.State = CoreInstalled
	return st
}

// Install fetches, verifies and unpacks the Native core this module pins for this host into the
// cache. It is idempotent: an install that verifies makes no request, and a directory that does not
// verify is replaced. With a core directory (WithCoreDir) nothing is downloaded: the directory is
// verified. progress, when not nil, gets the bytes done and the total of the download.
func (c *Core) Install(ctx context.Context, progress func(done, total int64)) error {
	w := c.w
	if err := ctx.Err(); err != nil {
		return ctxError(err)
	}
	t, err := hostTarget()
	if err != nil {
		return err
	}
	p, err := loadPin()
	if err != nil {
		return err
	}
	pinned, err := p.forTarget(t.id)
	if err != nil {
		return err
	}
	if w.coreOverride() != "" {
		if st := c.Status(); st.State != CoreInstalled {
			return st.Err
		}
		return nil
	}
	final, err := w.coreDirectory(p, t)
	if err != nil {
		return err
	}
	versionDir := filepath.Dir(final)
	if err := os.MkdirAll(versionDir, 0o777); err != nil {
		return NewError(CacheUnusable, fmt.Sprintf("cannot create %s (is the cache root a file, or not writable?): pass another WithCacheDir or set %s", versionDir, cacheEnv))
	}
	unlock, err := lockInstall(ctx, filepath.Join(versionDir, "."+t.id+".lock"))
	if err != nil {
		return err
	}
	defer unlock()

	// Under the lock: a second installer that waited finds the first one's result.
	if st := c.Status(); st.State == CoreInstalled {
		ensureCliBit(final)
		return nil
	}
	sweep(versionDir, t.id)
	suffix := randomHex(4)
	archive := filepath.Join(versionDir, "."+t.id+".download-"+suffix)
	staging := filepath.Join(versionDir, "."+t.id+".staging-"+suffix)
	old := filepath.Join(versionDir, "."+t.id+".old-"+suffix)
	defer func() {
		for _, s := range []string{archive, staging, old} {
			os.RemoveAll(s)
		}
	}()
	url := p.assetURL(w.mirrorBase(), pinned)
	w.logf("downloading %s to %s", pinned.asset, archive)
	if err := w.download(ctx, url, pinned, archive, progress); err != nil {
		return err
	}
	if err := os.Mkdir(staging, 0o700); err != nil {
		return NewError(CacheUnusable, "cannot create "+staging)
	}
	w.logf("unpacking into %s", staging)
	names, err := defaultUnpacker().unpack(archive, staging)
	if err != nil {
		return err
	}
	if err := checkUnpacked(staging, names, pinned); err != nil {
		return err
	}
	// Verified: now the modes a shared install has, whatever the umask was.
	for _, n := range names {
		mode := os.FileMode(0o644)
		if n == cliName {
			mode = 0o755
		}
		os.Chmod(filepath.Join(staging, n), mode)
	}
	os.Chmod(staging, 0o755)
	if _, err := os.Lstat(final); err == nil {
		// Something is there and did not verify: move it aside, never merge into it.
		if err := os.Rename(final, old); err != nil {
			return NewError(CacheUnusable, "cannot replace "+final)
		}
	}
	if err := os.Rename(staging, final); err != nil {
		return NewError(CacheUnusable, "cannot move "+staging+" to "+final)
	}
	w.logf("installed the Native core %s for %s in %s", p.coreVersion, t.id, final)
	return nil
}

func ensureCliBit(dir string) {
	cli := filepath.Join(dir, cliName)
	if st, err := os.Stat(cli); err == nil && st.Mode().Perm()&0o111 == 0 {
		os.Chmod(cli, 0o755)
	}
}

var scratchRe = regexp.MustCompile(`^\.[A-Za-z0-9_.-]+\.(download|staging|old)-[0-9a-f]+$`)

// sweep removes scratch left by an installer that died: we hold the lock, so nothing else is working
// here. The names are the PHP SDK's, so each SDK sweeps the other's leftovers.
func sweep(versionDir, targetID string) {
	entries, _ := os.ReadDir(versionDir)
	prefix := "." + targetID + "."
	for _, e := range entries {
		if strings.HasPrefix(e.Name(), prefix) && scratchRe.MatchString(e.Name()) {
			os.RemoveAll(filepath.Join(versionDir, e.Name()))
		}
	}
}

func checkUnpacked(dir string, names []string, pinned pinnedTarget) error {
	for _, n := range names {
		if _, ok := pinned.files[n]; !ok && !contains(texts, n) {
			return NewError(CoreVerificationFailed, fmt.Sprintf("the archive holds '%s', which the pin does not list: nothing was installed", n))
		}
	}
	for _, name := range sortedKeys(pinned.files) {
		if !contains(names, name) {
			return NewError(CoreVerificationFailed, fmt.Sprintf("the archive lacks '%s', which the pin lists: nothing was installed", name))
		}
		got, err := hashFile(filepath.Join(dir, name))
		if err != nil || !equalHash(pinned.files[name], got) {
			return NewError(CoreVerificationFailed, fmt.Sprintf("'%s' in the archive does not match the SHA-256 the pin lists: nothing was installed", name))
		}
	}
	return nil
}

// download fetches the archive with one GET (no probe, no retry) and checks its size and SHA-256.
func (w *Whisper) download(ctx context.Context, url string, pinned pinnedTarget, to string, progress func(done, total int64)) error {
	client := w.cfg.httpClient
	if client == nil {
		client = &http.Client{Transport: http.DefaultTransport, CheckRedirect: redirectPolicy}
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return NewError(DownloadFailed, "the Native core URL is not valid: "+err.Error())
	}
	resp, err := client.Do(req)
	if err != nil {
		if cerr := ctx.Err(); cerr != nil {
			return ctxError(cerr)
		}
		return NewError(DownloadFailed, "the Native core could not be fetched from "+url+": "+err.Error())
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return NewError(DownloadFailed, fmt.Sprintf("the Native core download answered %d (is %s a release of this module's core?)", resp.StatusCode, url))
	}
	out, err := os.OpenFile(to, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o600)
	if err != nil {
		return NewError(CacheUnusable, "cannot write "+to+": pass another WithCacheDir or set "+cacheEnv)
	}
	defer out.Close()
	h := sha256.New()
	var have int64
	buf := make([]byte, 64*1024)
	for {
		n, rerr := resp.Body.Read(buf)
		if n > 0 {
			have += int64(n)
			if have > pinned.size {
				return NewError(CoreVerificationFailed, fmt.Sprintf("the server sent more than the %d bytes the pin lists for %s: the download was discarded", pinned.size, pinned.asset))
			}
			if _, werr := out.Write(buf[:n]); werr != nil {
				if errors.Is(werr, syscall.ENOSPC) {
					return NewError(InsufficientDiskSpace, "writing "+to+" failed (disk full?)")
				}
				return NewError(CacheUnusable, "writing "+to+" failed: "+werr.Error())
			}
			h.Write(buf[:n])
			if progress != nil {
				progress(have, pinned.size)
			}
		}
		if rerr == io.EOF {
			break
		}
		if rerr != nil {
			if cerr := ctx.Err(); cerr != nil {
				return ctxError(cerr)
			}
			return NewError(DownloadFailed, fmt.Sprintf("the connection for the Native core failed after %d of %d bytes", have, pinned.size))
		}
	}
	if have < pinned.size {
		return NewError(DownloadFailed, fmt.Sprintf("the connection for the Native core closed after %d of %d bytes", have, pinned.size))
	}
	if !equalHash(pinned.sha256, hex.EncodeToString(h.Sum(nil))) {
		return NewError(CoreVerificationFailed, pinned.asset+" does not match the SHA-256 this module pins: the download was discarded")
	}
	return nil
}

// redirectPolicy is the PHP SDK's: at most 5 redirects, and never from https down to http.
func redirectPolicy(req *http.Request, via []*http.Request) error {
	if len(via) >= 5 {
		return errors.New("stopped after 5 redirects")
	}
	if via[len(via)-1].URL.Scheme == "https" && req.URL.Scheme != "https" {
		return errors.New("refused a redirect from https to " + req.URL.Scheme)
	}
	return nil
}

// requireRegularFile: core_not_installed when absent, core_verification_failed for a symlink or
// anything that is not a regular file.
func (w *Whisper) requireRegularFile(dir, name string) error {
	path := filepath.Join(dir, name)
	st, err := os.Lstat(path)
	if err != nil {
		where := dir
		if w.coreOverride() != "" {
			where = dir + " (" + coreDirEnv + " or WithCoreDir)"
		}
		return NewError(CoreNotInstalled, fmt.Sprintf("the Native core is not installed: %s does not exist; run `%s` (the core goes to %s)", path, installCommand, where))
	}
	if !st.Mode().IsRegular() {
		return NewError(CoreVerificationFailed, fmt.Sprintf("%s is not a regular file (a symlink or something else): it is never trusted; run `%s`", path, installCommand))
	}
	return nil
}

func mismatch(path string) error {
	return NewError(CoreVerificationFailed, fmt.Sprintf("%s does not match the SHA-256 this module pins for the Native core: it was replaced or damaged; run `%s` to replace it", path, installCommand))
}

func (w *Whisper) verifyFile(dir, name string, pinned pinnedTarget) error {
	expected, ok := pinned.files[name]
	if !ok {
		return NewError(Internal, "the pin has no hash for "+name)
	}
	if err := w.requireRegularFile(dir, name); err != nil {
		return err
	}
	path := filepath.Join(dir, name)
	got, err := hashFile(path)
	if err != nil {
		return NewError(CoreVerificationFailed, path+" cannot be read to verify it")
	}
	if !equalHash(expected, got) {
		return mismatch(path)
	}
	return nil
}

// verifiedLibrary is the core library hashed against the pin through a descriptor that stays open.
// The file is opened first and hashed through that descriptor; on Linux the load then goes through
// /proc/self/fd/N, so replacing the file by name between the check and the dlopen (a rename, a new
// symlink) does not change what is loaded. Writing into the very same file still can, and where
// /proc/self/fd is not there (macOS) the plain path is loaded: that window is documented in the
// support matrix. Resolves the target first, so platform_unsupported and cpu_unsupported come
// before anything is opened. The caller closes the file.
func (w *Whisper) verifiedLibrary() (path, loadPath string, f *os.File, err error) {
	t, err := hostTarget()
	if err != nil {
		return "", "", nil, err
	}
	p, err := loadPin()
	if err != nil {
		return "", "", nil, err
	}
	pinned, err := p.forTarget(t.id)
	if err != nil {
		return "", "", nil, err
	}
	dir, err := w.coreDirectory(p, t)
	if err != nil {
		return "", "", nil, err
	}
	name := libraryFor(t.id)
	if err := w.requireRegularFile(dir, name); err != nil {
		return "", "", nil, err
	}
	path = filepath.Join(dir, name)
	f, err = os.Open(path)
	if err != nil {
		return "", "", nil, NewError(CoreVerificationFailed, path+" cannot be opened to verify it")
	}
	if st, serr := f.Stat(); serr != nil || !st.Mode().IsRegular() {
		f.Close()
		return "", "", nil, NewError(CoreVerificationFailed, path+" cannot be opened to verify it")
	}
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		f.Close()
		return "", "", nil, NewError(CoreVerificationFailed, path+" cannot be read to verify it")
	}
	if !equalHash(pinned.files[name], hex.EncodeToString(h.Sum(nil))) {
		f.Close()
		return "", "", nil, mismatch(path)
	}
	return path, descriptorPath(f, path), f, nil
}

// pinnedVersion is the Native core version this module pins.
func pinnedVersion() (string, error) {
	p, err := loadPin()
	if err != nil {
		return "", err
	}
	return p.coreVersion, nil
}

func hashFile(path string) (string, error) {
	f, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer f.Close()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", err
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

func equalHash(a, b string) bool { return subtle.ConstantTimeCompare([]byte(a), []byte(b)) == 1 }

func sortedKeys(m map[string]string) []string { return slices.Sorted(maps.Keys(m)) }

// ctxError maps a context's error to the category the caller sees, keeping it as the cause:
// DeadlineExceeded is a timeout, Canceled an abort (#26 Q3).
func ctxError(err error) error {
	if errors.Is(err, context.DeadlineExceeded) {
		return newErrorf(Timeout, err, "the Timeout expired")
	}
	return newErrorf(Aborted, err, "the call was aborted")
}

func randomHex(n int) string {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		return fmt.Sprintf("%x", time.Now().UnixNano())[:n*2]
	}
	return hex.EncodeToString(b)
}
