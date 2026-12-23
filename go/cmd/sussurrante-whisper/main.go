// Command sussurrante-whisper is a thin layer over the whisper package: it installs the Native core
// into the cache (the same <cache>/core/<version>/<target>/ the PHP SDK uses) and reports its status.
//
//	go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper install [flags]
//	go run github.com/sussurrante/whisper-go/cmd/sussurrante-whisper status  [flags]
//
// Flags: --cache-root DIR, --mirror URL, --core-dir DIR (the same settings as the module's
// WithCacheDir, WithMirror and WithCoreDir, and their environment variables).
//
// Installing the default model, `models`, `doctor` and `transcribe` belong to the models ticket
// (#63): `install` installs the core only until then.
package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"os"
	"os/signal"

	whisper "github.com/sussurrante/whisper-go"
)

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	code := run(ctx, os.Args[1:], os.Stdout, os.Stderr)
	stop()
	os.Exit(code)
}

func run(ctx context.Context, args []string, stdout, stderr io.Writer) int {
	if len(args) == 0 || args[0] == "-h" || args[0] == "--help" || args[0] == "help" {
		fmt.Fprintln(stderr, "usage: sussurrante-whisper install|status [--cache-root DIR] [--mirror URL] [--core-dir DIR]")
		if len(args) == 0 {
			return 2
		}
		return 0
	}
	command := args[0]
	if command != "install" && command != "status" {
		fmt.Fprintf(stderr, "sussurrante-whisper: unknown command '%s' (install or status)\n", command)
		return 2
	}
	fs := flag.NewFlagSet(command, flag.ContinueOnError)
	fs.SetOutput(stderr)
	cache := fs.String("cache-root", "", "the cache root (default: SUSSURRANTE_WHISPER_CACHE or ~/.cache/sussurrante-whisper)")
	mirror := fs.String("mirror", "", "the base URL of core archives (default: SUSSURRANTE_WHISPER_MIRROR or https://github.com)")
	coreDir := fs.String("core-dir", "", "a directory that already holds the Native core (default: SUSSURRANTE_WHISPER_CORE_DIR)")
	if err := fs.Parse(args[1:]); err != nil {
		return 2
	}
	var opts []whisper.Option
	if *cache != "" {
		opts = append(opts, whisper.WithCacheDir(*cache))
	}
	if *mirror != "" {
		opts = append(opts, whisper.WithMirror(*mirror))
	}
	if *coreDir != "" {
		opts = append(opts, whisper.WithCoreDir(*coreDir))
	}
	if command == "install" {
		opts = append(opts, whisper.WithLogger(slog.New(messageHandler{stdout})))
	}
	w, err := whisper.New(opts...)
	if err != nil {
		fmt.Fprintln(stderr, "sussurrante-whisper:", err)
		return 1
	}
	if command == "install" {
		var last int
		progress := func(done, total int64) {
			if pct := int(done * 100 / max(total, 1)); pct/10 != last/10 {
				last = pct
				fmt.Fprintf(stdout, "  %d%%\n", pct)
			}
		}
		if err := w.Core().Install(ctx, progress); err != nil {
			fmt.Fprintln(stderr, "sussurrante-whisper:", err)
			return 1
		}
	}
	st := w.Core().Status()
	fmt.Fprintf(stdout, "native core %s: %s (target %s) in %s\n", orDash(st.Version), st.State, orDash(st.Target), orDash(st.Directory))
	if st.Err != nil {
		var e *whisper.Error
		if errors.As(st.Err, &e) {
			fmt.Fprintf(stdout, "  %s: %s\n", e.Category, e.Message)
		}
		if command == "install" || st.State != whisper.CoreInstalled {
			return 1
		}
	}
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
