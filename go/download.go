package whisper

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"time"
)

// stallTimeout is how long a read may get nothing before the transfer ends (a var: tests shorten it).
var stallTimeout = 30 * time.Second

const (
	hfEnv           = "HF_ENDPOINT"
	hfOfflineEnv    = "HF_HUB_OFFLINE"
	hfTokenEnv      = "HF_TOKEN"
	defaultHF       = "https://huggingface.co"
	maxRedirects    = 5
	downloadChunk   = 64 * 1024
	minBytesPerSec  = 8192.0
	slowGracePeriod = 30 * time.Second
)

// Download puts a registry model into the Model cache: staged as <sha256>.bin.part, resumed from there,
// held under the model's exclusive flock (shared with the PHP SDK and the Rust crate), and named
// <sha256>.bin only once its SHA-256 has been checked. A model that is present already needs no
// network: nothing happens, offline or not. progress, when not nil, gets (bytes done, bytes total).
//
// Failures: unknown_model; offline (not cached and offline mode is on: WithOffline, else
// HF_HUB_OFFLINE); cache_unusable; insufficient_disk_space; download_failed (an interruption keeps
// the .part for the next call, which resumes it); verification_failed (the download is discarded);
// invalid_options (a token with whitespace); timeout or aborted when ctx ends first (the .part stays).
func (m *Models) Download(ctx context.Context, id string, progress func(done, total int64)) error {
	entry, err := requireModel(id)
	if err != nil {
		return err
	}
	root, err := m.w.cacheRoot()
	if err != nil {
		return err
	}
	dir := modelDir(root, id)
	final := filepath.Join(dir, entry.SHA256+".bin")
	if presentSize(final, entry) {
		return nil
	}
	if m.w.isOffline() {
		return NewError(Offline, fmt.Sprintf("model '%s' is not in the cache and offline mode is on (HF_HUB_OFFLINE or WithOffline): download it while online", id))
	}
	if err := ctx.Err(); err != nil {
		return ctxError(err)
	}
	lock, _, err := m.w.lockModel(ctx, root, id, entry.SHA256, true, false)
	if err != nil {
		return err
	}
	defer lock.release()
	// A second downloader that waited finds the file the first one left.
	if presentSize(final, entry) {
		return nil
	}
	if _, err := os.Lstat(final); err == nil {
		os.Remove(final) // the wrong size, or a symlink: never trusted
	}
	return m.w.fetch(ctx, entry, dir, final, progress)
}

func (w *Whisper) isOffline() bool {
	if w.cfg.offline != nil {
		return *w.cfg.offline
	}
	switch strings.ToLower(os.Getenv(hfOfflineEnv)) {
	case "1", "on", "yes", "true":
		return true
	}
	return false
}

func (w *Whisper) modelURL(e RegistryEntry) string {
	base := w.cfg.hfEndpoint
	if base == "" {
		base = os.Getenv(hfEnv)
	}
	if base == "" {
		base = defaultHF
	}
	return fmt.Sprintf("%s/%s/resolve/%s/%s", strings.TrimRight(base, "/"), e.source.Repo, e.source.Revision, e.source.File)
}

func (w *Whisper) hfTokenValue() (string, error) {
	token := w.cfg.hfToken
	if !w.cfg.hasHFToken {
		token = os.Getenv(hfTokenEnv)
	}
	for i := 0; i < len(token); i++ {
		if token[i] <= 0x20 || token[i] == 0x7f {
			return "", NewError(InvalidOptions, "the Hugging Face token holds whitespace or a control character")
		}
	}
	return token, nil
}

func cacheWriteError(path string, err error) error {
	if errors.Is(err, syscall.ENOSPC) {
		return NewError(InsufficientDiskSpace, "writing "+path+" failed: the disk is full")
	}
	return NewError(CacheUnusable, fmt.Sprintf("cannot write %s (%v): pass another WithCacheDir or set %s", path, err, cacheEnv))
}

func (w *Whisper) fetch(ctx context.Context, e RegistryEntry, dir, final string, progress func(done, total int64)) error {
	part := filepath.Join(dir, e.SHA256+".bin.part")
	if st, err := os.Lstat(part); err == nil && st.Mode()&os.ModeSymlink != 0 {
		os.Remove(part)
	}
	var have int64
	if isRegular(part) {
		if st, err := os.Stat(part); err == nil {
			have = st.Size()
		}
	}
	if have > e.Size {
		os.Remove(part)
		have = 0
	}
	hasher := sha256.New()
	if have > 0 {
		// Resume: the .part is hashed again, then the transfer continues behind it.
		f, err := os.Open(part)
		if err != nil {
			return cacheWriteError(part, err)
		}
		_, err = io.Copy(hasher, f)
		f.Close()
		if err != nil {
			return cacheWriteError(part, err)
		}
	}
	if have < e.Size {
		token, err := w.hfTokenValue()
		if err != nil {
			return err
		}
		// A read that gets nothing for stallTimeout ends the transfer (the caller's throughput floor ends
		// a drip): the watchdog cancels the request's own context, not the caller's.
		rctx, stop := context.WithCancel(ctx)
		defer stop()
		resp, err := w.openModel(rctx, w.modelURL(e), have, token)
		if err != nil {
			return err
		}
		defer resp.Body.Close()
		switch {
		case resp.StatusCode == http.StatusOK && have > 0:
			// The server ignored the Range header: start again, never append to a stale prefix.
			have = 0
			hasher.Reset()
		case resp.StatusCode == http.StatusPartialContent && !startsAt(resp.Header.Get("Content-Range"), have):
			return NewError(DownloadFailed, fmt.Sprintf("the server answered the ranged request for '%s' with a different range: %s", e.ID, orNone(resp.Header.Get("Content-Range"))))
		}
		flags := os.O_CREATE | os.O_WRONLY
		if have > 0 {
			flags |= os.O_APPEND
		} else {
			flags |= os.O_TRUNC
		}
		out, err := os.OpenFile(part, flags, 0o666)
		if err != nil {
			return cacheWriteError(part, err)
		}
		err = w.copyModel(ctx, rctx, stop, resp.Body, out, hasher, have, e, part, progress)
		if err == nil {
			err = out.Sync() // durable before the rename names it verified
			if err != nil {
				err = cacheWriteError(part, err)
			}
		}
		out.Close()
		if err != nil {
			return err
		}
	}
	if progress != nil {
		progress(e.Size, e.Size)
	}
	if hex.EncodeToString(hasher.Sum(nil)) != e.SHA256 {
		os.Remove(part)
		return NewError(VerificationFailed, fmt.Sprintf("model '%s' failed its SHA-256 check: the download was discarded", e.ID))
	}
	if err := os.Rename(part, final); err != nil {
		return NewError(CacheUnusable, fmt.Sprintf("cannot move %s to %s: %v", part, final, err))
	}
	return nil
}

func orNone(s string) string {
	if s == "" {
		return "none"
	}
	return s
}

func (w *Whisper) copyModel(ctx, rctx context.Context, stop context.CancelFunc, body io.Reader, out *os.File, hasher io.Writer, have int64, e RegistryEntry, part string, progress func(done, total int64)) error {
	began := time.Now()
	var received int64
	buf := make([]byte, downloadChunk)
	watchdog := time.AfterFunc(stallTimeout, stop)
	defer watchdog.Stop()
	for {
		watchdog.Reset(stallTimeout)
		n, rerr := body.Read(buf)
		if n > 0 {
			if have+int64(n) > e.Size {
				// Not resumable: the next try would meet the same too-long body. Start clean.
				os.Remove(part)
				return NewError(VerificationFailed, fmt.Sprintf("the server sent more than the %d bytes the registry lists for '%s'", e.Size, e.ID))
			}
			if _, err := out.Write(buf[:n]); err != nil {
				return cacheWriteError(part, err)
			}
			hasher.Write(buf[:n])
			have += int64(n)
			received += int64(n)
			if elapsed := time.Since(began); elapsed > slowGracePeriod && float64(received)/elapsed.Seconds() < minBytesPerSec {
				return NewError(DownloadFailed, fmt.Sprintf("the transfer of '%s' is too slow (%d bytes in %.0f s, below %.0f bytes/s): the partial file is kept and the next download resumes it", e.ID, received, elapsed.Seconds(), minBytesPerSec))
			}
			if progress != nil {
				progress(have, e.Size)
			}
		}
		if rerr == io.EOF {
			break
		}
		if rerr != nil {
			if cerr := ctx.Err(); cerr != nil {
				return ctxError(cerr)
			}
			if rctx.Err() != nil {
				rerr = fmt.Errorf("nothing received for %v", stallTimeout)
			}
			return NewError(DownloadFailed, fmt.Sprintf("the connection for '%s' failed after %d of %d bytes (%v); the partial file is kept and the next download resumes it", e.ID, have, e.Size, rerr))
		}
	}
	if have < e.Size {
		return NewError(DownloadFailed, fmt.Sprintf("the connection for '%s' closed after %d of %d bytes; the partial file is kept and the next download resumes it", e.ID, have, e.Size))
	}
	return nil
}

func startsAt(contentRange string, from int64) bool {
	rest, ok := strings.CutPrefix(contentRange, "bytes ")
	if !ok {
		return false
	}
	first, _, _ := strings.Cut(rest, "-")
	n, err := strconv.ParseInt(first, 10, 64)
	return err == nil && n == from
}

// downloadClient is the client a model download goes through: the injected one or a default that
// uses the environment's proxy and the system's roots, with no total timeout (a model is gigabytes;
// the throughput floor ends a drip). Redirects are followed by hand, so it never follows its own.
func (w *Whisper) downloadClient() *http.Client {
	var c http.Client
	if w.cfg.httpClient != nil {
		c = *w.cfg.httpClient
	} else {
		t := http.DefaultTransport.(*http.Transport).Clone()
		t.ResponseHeaderTimeout = 30 * time.Second
		t.DisableCompression = true
		c.Transport = t
	}
	c.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	return &c
}

// redact is a URL for a message: no credentials, no query (signed CDN URLs carry secrets there).
func redact(u *url.URL) string {
	return u.Scheme + "://" + u.Host + u.Path
}

func origin(u *url.URL) string {
	port := u.Port()
	if port == "" {
		port = "80"
		if u.Scheme == "https" {
			port = "443"
		}
	}
	return strings.ToLower(u.Scheme) + "://" + strings.ToLower(u.Hostname()) + ":" + port
}

func assertHop(from, to *url.URL) error {
	scheme := strings.ToLower(to.Scheme)
	if scheme != "http" && scheme != "https" {
		return NewError(DownloadFailed, fmt.Sprintf("refusing to fetch a model over the scheme '%s': only http and https are used", scheme))
	}
	if from != nil && strings.ToLower(from.Scheme) == "https" && scheme == "http" {
		return NewError(DownloadFailed, fmt.Sprintf("refusing a redirect from https to http: %s -> %s", redact(from), redact(to)))
	}
	return nil
}

// openModel GETs the URL from byte `from`, following redirects by hand: the Range header goes to every
// hop, the token only to the first URL's origin, never to the CDN it redirects to (Go's own client would
// also pass it to subdomains). The answer is a 200 or a 206.
func (w *Whisper) openModel(ctx context.Context, rawURL string, from int64, token string) (*http.Response, error) {
	cur, err := url.Parse(rawURL)
	if err != nil || cur.Host == "" {
		return nil, NewError(DownloadFailed, "the model endpoint is not a valid URL")
	}
	if err := assertHop(nil, cur); err != nil {
		return nil, err
	}
	home := origin(cur)
	client := w.downloadClient()
	for range maxRedirects + 1 {
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, cur.String(), nil)
		if err != nil {
			return nil, NewError(DownloadFailed, "the model URL is not valid: "+err.Error())
		}
		req.Header.Set("Accept-Encoding", "identity")
		req.Header.Set("User-Agent", "sussurrante-whisper-go")
		if from > 0 {
			req.Header.Set("Range", fmt.Sprintf("bytes=%d-", from))
		}
		if token != "" && origin(cur) == home {
			req.Header.Set("Authorization", "Bearer "+token)
		}
		resp, err := client.Do(req)
		if err != nil {
			if cerr := ctx.Err(); cerr != nil {
				return nil, ctxError(cerr)
			}
			var uerr *url.Error
			if errors.As(err, &uerr) {
				err = uerr.Err
			}
			return nil, NewError(DownloadFailed, fmt.Sprintf("cannot reach %s: %v", redact(cur), err))
		}
		if resp.StatusCode >= 300 && resp.StatusCode < 400 && resp.Header.Get("Location") != "" {
			next, perr := cur.Parse(resp.Header.Get("Location"))
			resp.Body.Close()
			if perr != nil {
				return nil, NewError(DownloadFailed, "the server sent an unusable redirect from "+redact(cur))
			}
			if err := assertHop(cur, next); err != nil {
				return nil, err
			}
			cur = next
			continue
		}
		if resp.StatusCode == http.StatusOK || resp.StatusCode == http.StatusPartialContent {
			return resp, nil
		}
		resp.Body.Close()
		hint := ""
		if token == "" && (resp.StatusCode == 401 || resp.StatusCode == 403) {
			hint = " (set HF_TOKEN?)"
		}
		return nil, NewError(DownloadFailed, fmt.Sprintf("the server answered %d for %s%s", resp.StatusCode, redact(cur), hint))
	}
	return nil, NewError(DownloadFailed, "too many redirects for "+redact(cur))
}
