//go:build unix

package whisper_test

import (
	"bufio"
	"context"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"
)

// One model cache, three languages: a model the PHP SDK downloaded is reused by this module and the
// other way round, and the per-model lock is held across both. The PHP side is the SDK's own model
// management and its own lock (tests/models_interop.php), so this is also the runtime proof that the
// module's flock and PHP's flock() exclude each other (a flock and an fcntl lock do not conflict).
//
// Needs `php` (PHP= names it; any 8.3+, no ext-ffi), `composer install` in php/ and `cargo xtask core
// fetch`. Where PHP is missing the tests skip, unless SUSSURRANTE_WHISPER_REQUIRE_PHP is set (CI).

type php struct{ bin, autoload string }

func findPHP(t *testing.T) php {
	t.Helper()
	bin := os.Getenv("PHP")
	if bin == "" {
		bin = "php"
	}
	autoload, _ := filepath.Abs(filepath.Join("..", "php", "vendor", "autoload.php"))
	_, err := os.Stat(autoload)
	if err == nil {
		err = exec.Command(bin, "-v").Run()
	}
	if err != nil {
		if os.Getenv("SUSSURRANTE_WHISPER_REQUIRE_PHP") != "" {
			t.Fatalf("PHP and php/vendor are required here (SUSSURRANTE_WHISPER_REQUIRE_PHP): %v", err)
		}
		t.Skipf("no PHP with php/vendor: %v", err)
	}
	return php{bin, autoload}
}

func (p php) command(action, root string, rest ...string) *exec.Cmd {
	script, _ := filepath.Abs(filepath.Join("tests", "models_interop.php"))
	return exec.Command(p.bin, append([]string{script, p.autoload, action, root}, rest...)...)
}

func (p php) run(t *testing.T, action, root string, rest ...string) string {
	t.Helper()
	out, err := p.command(action, root, rest...).CombinedOutput()
	if err != nil {
		t.Fatalf("php %s: %v\n%s", action, err, out)
	}
	return strings.TrimSpace(string(out))
}

func TestAModelPHPDownloadedIsReusedByGoAndTheOtherWayRound(t *testing.T) {
	p := findPHP(t)
	h := newHub(t, serveRange)
	root := t.TempDir()
	ctx := context.Background()
	w := newWhisper(t, root, downloadOpts(h)...)

	p.run(t, "download", root, h.URL)
	if got := p.run(t, "list", root); got != "present" {
		t.Fatalf("php lists %q", got)
	}
	before := len(h.requests())
	if err := w.Models().Download(ctx, sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if err := w.Models().Verify(ctx, sileroID); err != nil {
		t.Fatal(err)
	}
	if len(h.requests()) != before {
		t.Error("Go downloaded what PHP had cached")
	}

	other := t.TempDir()
	if err := newWhisper(t, other, downloadOpts(h)...).Models().Download(ctx, sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if got := p.run(t, "verify", other); got != "verified" {
		t.Errorf("php verify: %q", got)
	}
	if got := p.run(t, "list", other); got != "present" {
		t.Errorf("php lists %q", got)
	}
}

func TestGoWaitsOnTheLockPHPHoldsAndFindsTheFileItLeft(t *testing.T) {
	p := findPHP(t)
	h := newHub(t, serveRange)
	root := t.TempDir()
	staged := filepath.Join(t.TempDir(), "silero.bin")
	if err := os.WriteFile(staged, h.body, 0o666); err != nil {
		t.Fatal(err)
	}
	holder := p.command("hold", root, "1.5", staged)
	out, err := holder.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := holder.Start(); err != nil {
		t.Fatal(err)
	}
	defer holder.Wait()
	if line, _ := bufio.NewReader(out).ReadString('\n'); strings.TrimSpace(line) != "locked" {
		t.Fatalf("php said %q", line)
	}
	began := time.Now()
	if err := newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if waited := time.Since(began); waited < time.Second {
		t.Errorf("Go did not wait for PHP's lock (%v)", waited)
	}
	if len(h.requests()) != 0 {
		t.Error("Go downloaded what PHP left behind")
	}
}

func TestPHPWaitsOnTheLockGoHolds(t *testing.T) {
	p := findPHP(t)
	release := make(chan struct{})
	started := make(chan struct{}, 1)
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		started <- struct{}{}
		<-release
		serveRange(h, w, r)
	})
	root := t.TempDir()
	done := make(chan error, 1)
	go func() {
		done <- newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil)
	}()
	<-started // Go holds the lock and is in the request
	acquire := p.command("acquire", root)
	outc := make(chan string, 1)
	go func() {
		b, _ := acquire.CombinedOutput()
		outc <- strings.TrimSpace(string(b))
	}()
	time.Sleep(700 * time.Millisecond)
	close(release)
	if err := <-done; err != nil {
		t.Fatal(err)
	}
	got := <-outc
	fields := strings.Fields(got)
	if len(fields) != 2 || fields[0] != "waited" {
		t.Fatalf("php did not wait for Go's lock: %q", got)
	}
	if secs, _ := strconv.ParseFloat(fields[1], 64); secs < 0.5 {
		t.Errorf("php waited only %vs", secs)
	}
}
