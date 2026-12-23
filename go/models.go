package whisper

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"regexp"
	"sort"
)

// ModelState is where a registry model stands in the Model cache.
type ModelState string

const (
	// StatePresent: verified, under its content-pinned name, with the registry's size.
	StatePresent ModelState = "present"
	// StateMissing: not in the cache.
	StateMissing ModelState = "missing"
	// StateStale: a file the registry no longer vouches for (see Models.Prune).
	StateStale ModelState = "stale"
)

// ModelStatus is one line of Models.List.
type ModelStatus struct {
	// ID is the Model ID (the cache directory's name for a stale entry).
	ID    string
	State ModelState
	// Path and Size are set for a present or stale entry.
	Path string
	Size int64
}

// Models is model management over the Model cache. It is cheap to make and safe for concurrent use.
// A Custom model (a path) never appears here.
type Models struct{ w *Whisper }

// Models returns the model management of this Whisper.
func (w *Whisper) Models() *Models { return &Models{w: w} }

// CacheRoot is the model cache root in effect: WithCacheDir, else SUSSURRANTE_WHISPER_CACHE, else
// $XDG_CACHE_HOME/sussurrante-whisper, else ~/.cache/sussurrante-whisper.
func (m *Models) CacheRoot() (string, error) { return m.w.cacheRoot() }

// Path is the cached file of a registry model, when it is there: a regular file of the registry's
// size, which exists under its content-pinned name only once verified. It is false for a model that is
// missing, an ID the registry does not list, or a cache root that cannot be worked out.
func (m *Models) Path(id string) (string, bool) {
	entry, ok := findModel(id)
	if !ok {
		return "", false
	}
	path, err := m.pinnedPath(entry)
	if err != nil || !presentSize(path, entry) {
		return "", false
	}
	return path, true
}

func (m *Models) pinnedPath(entry RegistryEntry) (string, error) {
	root, err := m.w.cacheRoot()
	if err != nil {
		return "", err
	}
	return filepath.Join(modelDir(root, entry.ID), entry.SHA256+".bin"), nil
}

// presentSize: a regular file (never a symlink) of the registry's size.
func presentSize(path string, entry RegistryEntry) bool {
	st, err := os.Lstat(path)
	return err == nil && st.Mode().IsRegular() && st.Size() == entry.Size
}

// requireModel is the registry's entry for a Model ID, or unknown_model (with a ./<name> hint when
// such a file exists).
func requireModel(id string) (RegistryEntry, error) {
	if e, ok := findModel(id); ok {
		return e, nil
	}
	hint := ""
	if st, err := os.Stat(id); err == nil && st.Mode().IsRegular() {
		hint = fmt.Sprintf(" A file named '%s' exists here: pass './%s' to use it as a Custom model.", id, id)
	}
	return RegistryEntry{}, NewError(UnknownModel, fmt.Sprintf("'%s' is not a model ID in the registry (a Custom model is a path containing '%c').%s", id, os.PathSeparator, hint))
}

func (m *Models) existingRoot() (string, error) {
	root, err := m.w.cacheRoot()
	if err != nil {
		return "", err
	}
	if st, err := os.Stat(root); err == nil && !st.IsDir() {
		return "", NewError(CacheUnusable, fmt.Sprintf("the model cache root %s is not a directory: pass another WithCacheDir or set %s", root, cacheEnv))
	}
	return root, nil
}

type fileKind int

const (
	kindBin fileKind = iota
	kindPart
	kindLock
)

type found struct {
	id    string
	kind  fileKind
	path  string
	bytes int64
	stale bool
}

var entryName = regexp.MustCompile(`^([0-9a-f]{64})\.(bin|bin\.part|lock)$`)

// entries lists every models/<dir>/<64 hex>.(bin|bin.part|lock) below the root; directories and files
// that are symlinks are skipped. A .lock is stale when its hash is not the directory's current one.
func entries(root string) []found {
	var out []found
	dirs, _ := os.ReadDir(filepath.Join(root, "models")) // sorted by name
	for _, d := range dirs {
		dir := filepath.Join(root, "models", d.Name())
		if !isDir(dir) {
			continue
		}
		current, hasCurrent := findModel(d.Name())
		files, _ := os.ReadDir(dir)
		for _, f := range files {
			match := entryName.FindStringSubmatch(f.Name())
			if match == nil {
				continue
			}
			path := filepath.Join(dir, f.Name())
			st, err := os.Lstat(path)
			if err != nil || !st.Mode().IsRegular() {
				continue
			}
			kind := map[string]fileKind{"bin": kindBin, "bin.part": kindPart, "lock": kindLock}[match[2]]
			isCurrent := hasCurrent && current.SHA256 == match[1]
			// The current file is stale when its size is wrong; a current .part or .lock never is.
			stale := !isCurrent || (kind == kindBin && current.Size != st.Size())
			out = append(out, found{id: d.Name(), kind: kind, path: path, bytes: st.Size(), stale: stale})
		}
	}
	return out
}

// List shows every registry model as present or missing, then every stale file: an entry the registry
// no longer lists, or a current file of the wrong size. Loose files in models/ (the tooling's flat dev
// cache, say) are not cache entries and are never listed. A .part of the current file is a download
// in progress, not stale.
func (m *Models) List() ([]ModelStatus, error) {
	root, err := m.existingRoot()
	if err != nil {
		return nil, err
	}
	var out []ModelStatus
	for _, e := range embeddedRegistry() {
		file := filepath.Join(modelDir(root, e.ID), e.SHA256+".bin")
		if presentSize(file, e) {
			out = append(out, ModelStatus{ID: e.ID, State: StatePresent, Path: file, Size: e.Size})
		} else {
			out = append(out, ModelStatus{ID: e.ID, State: StateMissing})
		}
	}
	for _, f := range entries(root) {
		if f.stale && f.kind != kindLock {
			out = append(out, ModelStatus{ID: f.id, State: StateStale, Path: f.path, Size: f.bytes})
		}
	}
	return out, nil
}

// Verify checks a cached model against its SHA-256 (a full re-hash, on demand; loading only checks
// the size), under the model's lock, so it waits for a download in progress. A file that fails is
// removed: a file at its final name is supposed to have been verified, and a corrupt one would look
// verified for ever. The cache is re-downloadable, so removing is safe. An absent model is
// model_missing; a mismatch is verification_failed.
func (m *Models) Verify(ctx context.Context, id string) error {
	entry, err := requireModel(id)
	if err != nil {
		return err
	}
	root, err := m.w.cacheRoot()
	if err != nil {
		return err
	}
	lock, state, err := m.w.lockModel(ctx, root, id, entry.SHA256, false, true)
	if err != nil {
		return err
	}
	defer lock.release()
	path := filepath.Join(modelDir(root, id), entry.SHA256+".bin")
	if state == lockNoDir || !isRegular(path) {
		return NewError(ModelMissing, fmt.Sprintf("model '%s' is not in the cache: run Models().Download(ctx, \"%s\", nil)", id, id))
	}
	if st, err := os.Stat(path); err == nil && st.Size() == entry.Size {
		got, err := sha256File(ctx, path)
		switch {
		case err != nil && ctx.Err() != nil:
			return ctxError(ctx.Err())
		case err != nil:
			// A read error says nothing about the content: never remove a model for it.
			return NewError(CacheUnusable, fmt.Sprintf("cannot read %s to verify it: %v", path, err))
		case got == entry.SHA256:
			return nil
		}
	}
	const readOnly = "; the cache is read-only, so the file was left in place: remove it where the cache is writable and download it again"
	if state == lockReadOnly {
		// No lock (a read-only cache): never delete without it, only report.
		return NewError(VerificationFailed, fmt.Sprintf("model '%s' does not match its SHA-256%s", id, readOnly))
	}
	if os.Remove(path) != nil {
		return NewError(VerificationFailed, fmt.Sprintf("model '%s' does not match its SHA-256%s", id, readOnly))
	}
	return NewError(VerificationFailed, fmt.Sprintf("model '%s' does not match its SHA-256: the file was removed, download it again", id))
}

// Prune removes what List calls stale, with the lock files of stale hashes and the model directories
// that end up empty, and returns the removed paths relative to the cache root. It never touches a
// current file, a current .part, a loose file or a symlink.
func (m *Models) Prune() ([]string, error) {
	root, err := m.existingRoot()
	if err != nil {
		return nil, err
	}
	removed := []string{}
	relative := func(p string) string {
		if r, err := filepath.Rel(root, p); err == nil {
			return filepath.ToSlash(r)
		}
		return p
	}
	for _, f := range entries(root) {
		if !f.stale {
			continue
		}
		current, hasCurrent := findModel(f.id)
		if !hasCurrent || filepath.Base(f.path) != current.SHA256+".bin" {
			// A stale hash or a removed ID: no downloader works on it.
			if os.Remove(f.path) == nil {
				removed = append(removed, relative(f.path))
			}
			continue
		}
		// A current name of the wrong size: re-check it under the model's lock.
		lock, state, err := m.w.lockModel(context.Background(), root, f.id, current.SHA256, false, true)
		if err != nil {
			return removed, err
		}
		if st, serr := os.Lstat(f.path); state == lockHeld && serr == nil && st.Mode().IsRegular() && st.Size() != current.Size && os.Remove(f.path) == nil {
			removed = append(removed, relative(f.path))
		}
		lock.release()
	}
	// os.Remove on a directory only succeeds when it is empty; a downloader's mkdir-then-lock is retried.
	dirs, _ := os.ReadDir(filepath.Join(root, "models"))
	sort.Slice(dirs, func(i, j int) bool { return dirs[i].Name() < dirs[j].Name() })
	for _, d := range dirs {
		if p := filepath.Join(root, "models", d.Name()); isDir(p) {
			os.Remove(p)
		}
	}
	return removed, nil
}

func sha256File(ctx context.Context, path string) (string, error) {
	f, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer f.Close()
	h := sha256.New()
	buf := make([]byte, 1<<16)
	for {
		n, err := f.Read(buf)
		h.Write(buf[:n])
		if err == io.EOF {
			break
		}
		if err != nil {
			return "", err
		}
		if ctx.Err() != nil {
			return "", ctx.Err()
		}
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}
