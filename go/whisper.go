package whisper

import (
	"fmt"
	"log/slog"
	"net/http"
	"os"
	"strings"
	"time"
)

const (
	cacheEnv   = "SUSSURRANTE_WHISPER_CACHE"
	mirrorEnv  = "SUSSURRANTE_WHISPER_MIRROR"
	coreDirEnv = "SUSSURRANTE_WHISPER_CORE_DIR"

	defaultMirror = "https://github.com"

	// installCommand is what an error tells the reader to run. Inside a consumer module it resolves
	// to the version that module pins.
	installCommand = "go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper install"
)

// ffmpegMode is the external decoder's three states: auto-detect, off, or a path.
type ffmpegMode int

const (
	ffmpegAuto ffmpegMode = iota
	ffmpegOff
	ffmpegPath
)

type config struct {
	cacheDir   string
	hasCache   bool
	mirror     string
	coreDir    string
	ffmpeg     ffmpegMode
	ffmpegPath string
	threads    *int
	timeout    *time.Duration
	logger     *slog.Logger
	httpClient *http.Client

	offline      *bool
	hfEndpoint   string
	hfToken      string
	hasHFToken   bool
	defaultModel string
}

// Option configures New. Options are functional because an unset setting must differ from a zero
// one (an unset one reads its environment variable; a zero thread count is invalid_options).
type Option func(*config) error

// WithCacheDir sets the cache root: the Native core installs under <root>/core/<version>/<target>/
// and models under <root>/models/. Unset: SUSSURRANTE_WHISPER_CACHE, then $XDG_CACHE_HOME (absolute
// only) or ~/.cache, followed by /sussurrante-whisper.
func WithCacheDir(dir string) Option {
	return func(c *config) error {
		if dir == "" || strings.ContainsRune(dir, 0) {
			return NewError(CacheUnusable, "the cache directory is empty or holds a NUL byte")
		}
		c.cacheDir, c.hasCache = dir, true
		return nil
	}
}

// WithMirror sets the base URL of Native core archives (it may carry a path). Unset:
// SUSSURRANTE_WHISPER_MIRROR, then https://github.com.
func WithMirror(baseURL string) Option {
	return func(c *config) error { c.mirror = baseURL; return nil }
}

// WithCoreDir names a directory that already holds the Native core (a read-only image). It is
// checked against the same pin, and Install downloads nothing into it. Unset:
// SUSSURRANTE_WHISPER_CORE_DIR.
func WithCoreDir(dir string) Option {
	return func(c *config) error { c.coreDir = dir; return nil }
}

// WithFfmpegPath sets the external decoder's location. Unset: ffmpeg is found on PATH if there is one.
func WithFfmpegPath(path string) Option {
	return func(c *config) error {
		if path == "" {
			return NewError(InvalidOptions, "the ffmpeg path is empty (use WithoutFfmpeg to switch the external decoder off)")
		}
		c.ffmpeg, c.ffmpegPath = ffmpegPath, path
		return nil
	}
}

// WithoutFfmpeg switches the external decoder off.
func WithoutFfmpeg() Option {
	return func(c *config) error { c.ffmpeg, c.ffmpegPath = ffmpegOff, ""; return nil }
}

// WithThreads sets the default thread count; a call's Options.Threads wins. Nothing is checked here:
// a count outside 1 to 512 is invalid_options from the call that uses it.
func WithThreads(n int) Option {
	return func(c *config) error { c.threads = &n; return nil }
}

// WithTimeout sets the default Timeout of every call, covering the whole call (the wait for the
// model included); a context deadline that is earlier wins. A zero or negative Timeout is
// invalid_options from the call.
func WithTimeout(d time.Duration) Option {
	return func(c *config) error { c.timeout = &d; return nil }
}

// WithLogger sends the package's progress messages (the install's steps) to l at Info. Unset: nothing is logged.
func WithLogger(l *slog.Logger) Option {
	return func(c *config) error { c.logger = l; return nil }
}

// WithHTTPClient sets the HTTP client of downloads. Unset: a client that uses the environment's proxy
// and the system's roots.
func WithHTTPClient(h *http.Client) Option {
	return func(c *config) error { c.httpClient = h; return nil }
}

// WithOffline switches offline mode on or off: with it on, Models().Download of a model that is not
// cached is offline, and nothing touches the network. Unset: HF_HUB_OFFLINE (1, on, yes or true).
func WithOffline(offline bool) Option {
	return func(c *config) error { c.offline = &offline; return nil }
}

// WithHFEndpoint sets the base URL model downloads go to (it may carry a path; the model's route is
// appended). Unset: HF_ENDPOINT, then https://huggingface.co.
func WithHFEndpoint(baseURL string) Option {
	return func(c *config) error { c.hfEndpoint = baseURL; return nil }
}

// WithHFToken sets the Hugging Face token sent, as a Bearer token, to the endpoint's own origin only
// (never to a host it redirects to). Unset: HF_TOKEN. A token with whitespace or a control character
// is invalid_options from the download.
func WithHFToken(token string) Option {
	return func(c *config) error { c.hfToken, c.hasHFToken = token, true; return nil }
}

// WithDefaultModel sets the Model ID LoadDefault loads. Unset: DefaultModelID.
func WithDefaultModel(id string) Option {
	return func(c *config) error { c.defaultModel = id; return nil }
}

// Whisper is the package's entry point: a configuration and the Native core it loads. It is safe for
// concurrent use.
type Whisper struct {
	cfg config
}

// New builds a Whisper from options. It does no I/O and loads nothing.
func New(opts ...Option) (*Whisper, error) {
	var c config
	for _, o := range opts {
		if o == nil {
			continue
		}
		if err := o(&c); err != nil {
			return nil, err
		}
	}
	return &Whisper{cfg: c}, nil
}

// DefaultModel is the Model ID LoadDefault loads: WithDefaultModel's, or DefaultModelID.
func (w *Whisper) DefaultModel() string {
	if w.cfg.defaultModel != "" {
		return w.cfg.defaultModel
	}
	return DefaultModelID
}

// Core is the Native core install: its status, and the verified install step.
func (w *Whisper) Core() *Core { return &Core{w: w} }

func (w *Whisper) logf(format string, args ...any) {
	if w.cfg.logger != nil {
		w.cfg.logger.Info(fmt.Sprintf(format, args...))
	}
}

// cacheRoot is the cache root: the option, SUSSURRANTE_WHISPER_CACHE, $XDG_CACHE_HOME (absolute
// only), then ~/.cache (also on macOS: the layout is shared with the PHP SDK, so this is not
// os.UserCacheDir).
func (w *Whisper) cacheRoot() (string, error) {
	if w.cfg.hasCache {
		return trimSlash(w.cfg.cacheDir), nil
	}
	if env := os.Getenv(cacheEnv); env != "" {
		return trimSlash(env), nil
	}
	if xdg := os.Getenv("XDG_CACHE_HOME"); strings.HasPrefix(xdg, "/") {
		return trimSlash(xdg) + "/sussurrante-whisper", nil
	}
	if home := os.Getenv("HOME"); home != "" {
		return trimSlash(home) + "/.cache/sussurrante-whisper", nil
	}
	return "", NewError(CacheUnusable, "cannot work out the cache root (no HOME): pass WithCacheDir or set "+cacheEnv)
}

func trimSlash(p string) string {
	if t := strings.TrimRight(p, "/"); t != "" {
		return t
	}
	return "/"
}

// coreOverride is the directory WithCoreDir or SUSSURRANTE_WHISPER_CORE_DIR names, or "".
func (w *Whisper) coreOverride() string {
	dir := w.cfg.coreDir
	if dir == "" {
		dir = os.Getenv(coreDirEnv)
	}
	if dir == "" {
		return ""
	}
	return trimSlash(dir)
}

func (w *Whisper) mirrorBase() string {
	if w.cfg.mirror != "" {
		return w.cfg.mirror
	}
	if env := os.Getenv(mirrorEnv); env != "" {
		return env
	}
	return defaultMirror
}

// coreDirectory is where the core of this pin and target lives: the override, or the cache's
// core/<version>/<target>/ (the layout the PHP SDK uses, so the two share it).
func (w *Whisper) coreDirectory(p *pin, t target) (string, error) {
	if o := w.coreOverride(); o != "" {
		return o, nil
	}
	root, err := w.cacheRoot()
	if err != nil {
		return "", err
	}
	return root + "/core/" + p.coreVersion + "/" + t.id, nil
}
