// Command sussurrante-whisper is a thin layer over the whisper package.
//
//	go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper <command> [flags]
//
// Commands:
//
//	install [--model ID | --no-model]   the Native core, then the default model (or --model)
//	status                              the Native core's state
//	models [list]                       the registry's models in the cache, and the default model
//	models download|verify ID           put a model in the cache / check it against its SHA-256
//	models prune                        remove stale entries
//	doctor                              everything a transcription needs, and what is missing
//	transcribe [flags] FILE             transcribe a file with the default model (--model ID or a path)
//
// Settings, the same as the module's options and their environment variables: --cache-root DIR,
// --mirror URL, --core-dir DIR, --offline, --hf-endpoint URL, --default-model ID. The CLI is a layer
// over the public API and keeps no behaviour of its own: Ctrl-C is the context's abort.
package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"os"
	"os/exec"
	"os/signal"
	"strings"
	"time"

	whisper "github.com/sussurrante/whisper-go"
)

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	code := run(ctx, os.Args[1:], os.Stdout, os.Stderr)
	stop()
	os.Exit(code)
}

const usage = `usage: sussurrante-whisper <command> [flags]
  install [--model ID | --no-model]   install the Native core, then the default model
  status                              the Native core's state
  models [list]                       the models in the cache and the default model
  models download|verify ID           download a model / check it against its SHA-256
  models prune                        remove stale entries from the cache
  doctor                              check everything a transcription needs
  transcribe [flags] FILE             transcribe a file (--model ID or path, --language, --prompt,
                                      --threads, --timeout, --json, --ffmpeg PATH, --no-ffmpeg)
settings: --cache-root DIR --mirror URL --core-dir DIR --offline --hf-endpoint URL --default-model ID`

type settings struct {
	cache, mirror, coreDir, hfEndpoint, defaultModel string
	offline                                          bool
}

func (s *settings) register(fs *flag.FlagSet) {
	fs.StringVar(&s.cache, "cache-root", "", "the cache root (default: SUSSURRANTE_WHISPER_CACHE or ~/.cache/sussurrante-whisper)")
	fs.StringVar(&s.mirror, "mirror", "", "the base URL of core archives (default: SUSSURRANTE_WHISPER_MIRROR or https://github.com)")
	fs.StringVar(&s.coreDir, "core-dir", "", "a directory that already holds the Native core (default: SUSSURRANTE_WHISPER_CORE_DIR)")
	fs.BoolVar(&s.offline, "offline", false, "never touch the network for a model (default: HF_HUB_OFFLINE)")
	fs.StringVar(&s.hfEndpoint, "hf-endpoint", "", "the base URL of model downloads (default: HF_ENDPOINT or https://huggingface.co)")
	fs.StringVar(&s.defaultModel, "default-model", "", "the model used when none is named (default: "+whisper.DefaultModelID+")")
}

func (s *settings) options(extra ...whisper.Option) []whisper.Option {
	var opts []whisper.Option
	if s.cache != "" {
		opts = append(opts, whisper.WithCacheDir(s.cache))
	}
	if s.mirror != "" {
		opts = append(opts, whisper.WithMirror(s.mirror))
	}
	if s.coreDir != "" {
		opts = append(opts, whisper.WithCoreDir(s.coreDir))
	}
	if s.offline {
		opts = append(opts, whisper.WithOffline(true))
	}
	if s.hfEndpoint != "" {
		opts = append(opts, whisper.WithHFEndpoint(s.hfEndpoint))
	}
	if s.defaultModel != "" {
		opts = append(opts, whisper.WithDefaultModel(s.defaultModel))
	}
	return append(opts, extra...)
}

// parse reads flags that may come after the positional arguments, and returns the positionals.
func parse(fs *flag.FlagSet, args []string) ([]string, error) {
	var positional []string
	for {
		if err := fs.Parse(args); err != nil {
			return nil, err
		}
		if fs.NArg() == 0 {
			return positional, nil
		}
		positional = append(positional, fs.Arg(0))
		args = fs.Args()[1:]
	}
}

func run(ctx context.Context, args []string, stdout, stderr io.Writer) int {
	if len(args) == 0 || args[0] == "-h" || args[0] == "--help" || args[0] == "help" {
		fmt.Fprintln(stderr, usage)
		if len(args) == 0 {
			return 2
		}
		return 0
	}
	command := args[0]
	switch command {
	case "install", "status", "models", "doctor", "transcribe":
	default:
		fmt.Fprintf(stderr, "sussurrante-whisper: unknown command '%s'\n%s\n", command, usage)
		return 2
	}
	fs := flag.NewFlagSet(command, flag.ContinueOnError)
	fs.SetOutput(stderr)
	var s settings
	s.register(fs)
	var (
		model, language, prompt, ffmpeg string
		noModel, noFfmpeg, asJSON       bool
		threads                         int
		timeout                         time.Duration
	)
	switch command {
	case "install":
		fs.StringVar(&model, "model", "", "the model to install (default: the default model)")
		fs.BoolVar(&noModel, "no-model", false, "install the Native core only")
	case "transcribe", "doctor":
		fs.StringVar(&ffmpeg, "ffmpeg", "", "the path of the external decoder (default: ffmpeg on PATH)")
		fs.BoolVar(&noFfmpeg, "no-ffmpeg", false, "never use the external decoder")
	}
	switch command {
	case "transcribe":
		fs.StringVar(&model, "model", "", "a Model ID or the path of a Custom model (default: the default model)")
		fs.StringVar(&language, "language", "", "force a language by its engine code (default: detect it)")
		fs.StringVar(&prompt, "prompt", "", "an initial prompt for the decoder")
		fs.IntVar(&threads, "threads", 0, "the thread count, 1 to 512 (default: the core's own)")
		fs.DurationVar(&timeout, "timeout", 0, "the Timeout of the call, as 90s or 5m (default: none)")
		fs.BoolVar(&asJSON, "json", false, "print the Transcript as the specification's JSON")
	}
	positional, err := parse(fs, args[1:])
	if err != nil {
		return 2
	}
	var extra []whisper.Option
	switch {
	case command == "install":
		extra = append(extra, whisper.WithLogger(slog.New(messageHandler{stdout})))
	case command == "transcribe" && noFfmpeg:
		extra = append(extra, whisper.WithoutFfmpeg())
	case command == "transcribe" && ffmpeg != "":
		extra = append(extra, whisper.WithFfmpegPath(ffmpeg))
	}
	if command == "transcribe" && timeout != 0 {
		extra = append(extra, whisper.WithTimeout(timeout))
	}
	w, err := whisper.New(s.options(extra...)...)
	if err != nil {
		return fail(stderr, err)
	}
	c := &cli{ctx: ctx, w: w, out: stdout, errOut: stderr, ffmpeg: ffmpeg, noFfmpeg: noFfmpeg}
	switch command {
	case "install":
		if len(positional) > 0 {
			return c.usage()
		}
		return c.install(model, noModel)
	case "status":
		return c.status()
	case "models":
		return c.models(positional)
	case "doctor":
		return c.doctor()
	default:
		if len(positional) != 1 {
			return c.usage()
		}
		return c.transcribe(positional[0], model, whisper.Options{Language: language, Prompt: prompt, Threads: threads}, asJSON)
	}
}

type cli struct {
	ctx         context.Context
	w           *whisper.Whisper
	out, errOut io.Writer
	ffmpeg      string
	noFfmpeg    bool
}

func (c *cli) usage() int {
	fmt.Fprintln(c.errOut, usage)
	return 2
}

func fail(w io.Writer, err error) int {
	fmt.Fprintln(w, "sussurrante-whisper:", err)
	return 1
}

func (c *cli) progress(what string) func(done, total int64) {
	last := -1
	return func(done, total int64) {
		if total <= 0 {
			return
		}
		if pct := int(done * 100 / total); pct/10 != last/10 {
			last = pct
			fmt.Fprintf(c.out, "  %s %d%%\n", what, pct)
		}
	}
}

func (c *cli) install(model string, noModel bool) int {
	if err := c.w.Core().Install(c.ctx, c.progress("core")); err != nil {
		return fail(c.errOut, err)
	}
	if st := c.status(); st != 0 {
		return st
	}
	if noModel {
		return 0
	}
	if model == "" {
		model = c.w.DefaultModel()
	}
	fmt.Fprintf(c.out, "model %s: downloading\n", model)
	if err := c.w.Models().Download(c.ctx, model, c.progress("model")); err != nil {
		return fail(c.errOut, err)
	}
	fmt.Fprintf(c.out, "model %s: present\n", model)
	return 0
}

func (c *cli) status() int {
	st := c.w.Core().Status()
	fmt.Fprintf(c.out, "native core %s: %s (target %s) in %s\n", orDash(st.Version), st.State, orDash(st.Target), orDash(st.Directory))
	if st.Err != nil {
		var e *whisper.Error
		if errors.As(st.Err, &e) {
			fmt.Fprintf(c.out, "  %s: %s\n", e.Category, e.Message)
		}
		if st.State != whisper.CoreInstalled {
			return 1
		}
	}
	return 0
}

func (c *cli) models(positional []string) int {
	sub := "list"
	if len(positional) > 0 {
		sub = positional[0]
	}
	m := c.w.Models()
	switch {
	case sub == "list" && len(positional) <= 1:
		list, err := m.List()
		if err != nil {
			return fail(c.errOut, err)
		}
		for _, l := range list {
			where := ""
			if l.Path != "" {
				where = fmt.Sprintf("%d bytes  %s", l.Size, l.Path)
			}
			fmt.Fprintf(c.out, "%-26s %-8s %s\n", l.ID, l.State, where)
		}
		fmt.Fprintf(c.out, "default model: %s\n", c.w.DefaultModel())
	case (sub == "download" || sub == "verify") && len(positional) == 2:
		id := positional[1]
		var err error
		if sub == "download" {
			err = m.Download(c.ctx, id, c.progress(id))
		} else {
			err = m.Verify(c.ctx, id)
		}
		if err != nil {
			return fail(c.errOut, err)
		}
		fmt.Fprintf(c.out, "model %s: %s\n", id, map[string]string{"download": "present", "verify": "verified"}[sub])
	case sub == "prune" && len(positional) == 1:
		removed, err := m.Prune()
		if err != nil {
			return fail(c.errOut, err)
		}
		for _, p := range removed {
			fmt.Fprintf(c.out, "removed %s\n", p)
		}
		fmt.Fprintf(c.out, "%d stale file(s) removed\n", len(removed))
	default:
		return c.usage()
	}
	return 0
}

func (c *cli) doctor() int {
	problems := 0
	root, err := c.w.Models().CacheRoot()
	if err != nil {
		fmt.Fprintf(c.out, "cache root: %v\n", err)
		problems++
	} else {
		fmt.Fprintf(c.out, "cache root: %s\n", root)
	}
	st := c.w.Core().Status()
	fmt.Fprintf(c.out, "native core: %s (version %s, target %s)\n", st.State, orDash(st.Version), orDash(st.Target))
	if st.Err != nil {
		fmt.Fprintf(c.out, "  %v\n", st.Err)
	}
	if st.State != whisper.CoreInstalled {
		problems++
	}
	id := c.w.DefaultModel()
	state := "missing"
	if _, ok := c.w.Models().Path(id); ok {
		state = "present"
	}
	fmt.Fprintf(c.out, "default model: %s (%s)\n", id, state)
	if state == "missing" {
		fmt.Fprintf(c.out, "  run: sussurrante-whisper models download %s\n", id)
		problems++
	}
	switch {
	case c.noFfmpeg:
		fmt.Fprintln(c.out, "external decoder: off (--no-ffmpeg; WAV, MP3, FLAC and OGG/Vorbis only)")
	default:
		name := "ffmpeg"
		if c.ffmpeg != "" {
			name = c.ffmpeg
		}
		if path, err := exec.LookPath(name); err == nil {
			fmt.Fprintf(c.out, "external decoder: %s\n", path)
		} else {
			fmt.Fprintln(c.out, "external decoder: none (WAV, MP3, FLAC and OGG/Vorbis only)")
		}
	}
	if problems > 0 {
		return 1
	}
	return 0
}

func (c *cli) transcribe(file, model string, opts whisper.Options, asJSON bool) int {
	if model == "" {
		model = c.w.DefaultModel()
	}
	m, err := c.w.Load(model)
	if err != nil {
		return fail(c.errOut, err)
	}
	defer m.Close()
	t, err := m.Transcribe(c.ctx, whisper.File(file), opts)
	if err != nil {
		return fail(c.errOut, err)
	}
	if asJSON {
		b, err := json.Marshal(t)
		if err != nil {
			return fail(c.errOut, err)
		}
		fmt.Fprintln(c.out, string(b))
		return 0
	}
	fmt.Fprintln(c.out, strings.TrimSpace(t.Text))
	return 0
}

// messageHandler prints a record's message and nothing else: the install's steps, one per line.
type messageHandler struct{ w io.Writer }

func (h messageHandler) Enabled(context.Context, slog.Level) bool { return true }
func (h messageHandler) Handle(_ context.Context, r slog.Record) error {
	_, err := fmt.Fprintln(h.w, r.Message)
	return err
}
func (h messageHandler) WithAttrs([]slog.Attr) slog.Handler { return h }
func (h messageHandler) WithGroup(string) slog.Handler      { return h }

func orDash(s string) string {
	if s == "" {
		return "-"
	}
	return s
}
