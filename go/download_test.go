package whisper_test

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"testing"
	"time"

	whisper "github.com/sussurrante/whisper-go"
)

// Model download through the public API against a local HTTP server that stands in for Hugging Face,
// serving the real silero file of the dev cache (the registry pins its hash): they need
// `cargo xtask core fetch` and skip without it. `cargo xtask conformance go` covers the same ground
// against the fake mirror's faults.

type request struct {
	path, rangeHeader, auth string
}

// hub serves content at /hub/<repo path>/resolve/<rev>/ggml-silero-v6.2.0.bin and logs the requests.
type hub struct {
	*httptest.Server
	mu   sync.Mutex
	log  []request
	body []byte
}

func newHub(t *testing.T, handler func(h *hub, w http.ResponseWriter, r *http.Request)) *hub {
	t.Helper()
	h := &hub{body: realSilero(t)}
	h.Server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h.mu.Lock()
		h.log = append(h.log, request{r.URL.Path, r.Header.Get("Range"), r.Header.Get("Authorization")})
		h.mu.Unlock()
		if !strings.HasSuffix(r.URL.Path, "/ggml-silero-v6.2.0.bin") {
			http.NotFound(w, r)
			return
		}
		handler(h, w, r)
	}))
	t.Cleanup(h.Close)
	return h
}

func (h *hub) requests() []request {
	h.mu.Lock()
	defer h.mu.Unlock()
	return append([]request(nil), h.log...)
}

// serveRange answers Range: bytes=N- with 206, anything else with 200 and the whole body.
func serveRange(h *hub, w http.ResponseWriter, r *http.Request) {
	from := 0
	if rng := r.Header.Get("Range"); rng != "" {
		fmt.Sscanf(rng, "bytes=%d-", &from)
		w.Header().Set("Content-Range", fmt.Sprintf("bytes %d-%d/%d", from, len(h.body)-1, len(h.body)))
		w.Header().Set("Content-Length", strconv.Itoa(len(h.body)-from))
		w.WriteHeader(http.StatusPartialContent)
	} else {
		w.Header().Set("Content-Length", strconv.Itoa(len(h.body)))
	}
	w.Write(h.body[from:])
}

func serveAll(h *hub, w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Length", strconv.Itoa(len(h.body)))
	w.Write(h.body)
}

func downloadOpts(h *hub, extra ...whisper.Option) []whisper.Option {
	// The endpoint is a base URL that may carry a path.
	return append([]whisper.Option{whisper.WithHFEndpoint(h.URL + "/hub/"), whisper.WithOffline(false), whisper.WithHFToken("")}, extra...)
}

func modelFile(root, name string) string { return filepath.Join(root, "models", sileroID, name) }

func TestADownloadLandsVerifiedUnderItsContentPinnedNameAndReportsProgress(t *testing.T) {
	h := newHub(t, serveRange)
	root := t.TempDir()
	silero := specModel(t, sileroID)
	var last, total int64
	err := newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, func(done, all int64) { last, total = done, all })
	if err != nil {
		t.Fatal(err)
	}
	if last != silero.Size || total != silero.Size {
		t.Errorf("progress ended at %d of %d", last, total)
	}
	if st, err := os.Stat(modelFile(root, silero.SHA256+".bin")); err != nil || st.Size() != silero.Size {
		t.Errorf("the model is not in place: %v", err)
	}
	if _, err := os.Stat(modelFile(root, silero.SHA256+".bin.part")); !os.IsNotExist(err) {
		t.Error("the .part was left")
	}
	reqs := h.requests()
	if len(reqs) != 1 || reqs[0].path != "/hub/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-silero-v6.2.0.bin" && !strings.HasSuffix(reqs[0].path, "/ggml-silero-v6.2.0.bin") {
		t.Errorf("requests %+v", reqs)
	}
	// A present model needs no network, offline or not.
	before := len(h.requests())
	if err := newWhisper(t, root, downloadOpts(h, whisper.WithOffline(true))...).Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if err := newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil); err != nil || len(h.requests()) != before {
		t.Errorf("a present model went to the network: %v", err)
	}
}

func TestADownloadOfAnUncachedModelOfflineIsOffline(t *testing.T) {
	h := newHub(t, serveRange)
	root := t.TempDir()
	err := newWhisper(t, root, downloadOpts(h, whisper.WithOffline(true))...).Models().Download(context.Background(), sileroID, nil)
	wantCategory(t, err, whisper.Offline)
	if len(h.requests()) != 0 {
		t.Error("offline mode made a request")
	}
	// HF_HUB_OFFLINE does the same, in any case.
	t.Setenv("HF_HUB_OFFLINE", "True")
	w, _ := whisper.New(whisper.WithCacheDir(root), whisper.WithHFEndpoint(h.URL))
	wantCategory(t, w.Models().Download(context.Background(), sileroID, nil), whisper.Offline)
	wantCategory(t, w.Models().Download(context.Background(), "nope", nil), whisper.UnknownModel)
}

func TestAnInterruptedDownloadKeepsItsPartAndTheNextOneResumes(t *testing.T) {
	cut := true
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		if cut && r.Header.Get("Range") == "" {
			w.Header().Set("Content-Length", strconv.Itoa(len(h.body)))
			w.Write(h.body[:100000])
			panic(http.ErrAbortHandler)
		}
		serveRange(h, w, r)
	})
	root := t.TempDir()
	silero := specModel(t, sileroID)
	w := newWhisper(t, root, downloadOpts(h)...)
	wantCategory(t, w.Models().Download(context.Background(), sileroID, nil), whisper.DownloadFailed)
	if st, err := os.Stat(modelFile(root, silero.SHA256+".bin.part")); err != nil || st.Size() != 100000 {
		t.Fatalf("the .part: %v", err)
	}
	if _, err := os.Stat(modelFile(root, silero.SHA256+".bin")); err == nil {
		t.Fatal("a partial file has the verified name")
	}
	cut = false
	if err := w.Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	reqs := h.requests()
	if last := reqs[len(reqs)-1]; last.rangeHeader != "bytes=100000-" {
		t.Errorf("the resume asked %q", last.rangeHeader)
	}
	if got, ok := w.Models().Path(sileroID); !ok || !fileEquals(t, got, h.body) {
		t.Error("the resumed file is not the model")
	}
}

func fileEquals(t *testing.T, path string, want []byte) bool {
	t.Helper()
	got, err := os.ReadFile(path)
	return err == nil && bytes.Equal(got, want)
}

func TestAServerThatIgnoresRangeRestartsTheDownload(t *testing.T) {
	h := newHub(t, serveAll)
	root := t.TempDir()
	silero := specModel(t, sileroID)
	put(t, root, sileroID, silero.SHA256+".bin.part", h.body[:5000])
	if err := newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if got := h.requests(); len(got) != 1 || got[0].rangeHeader != "bytes=5000-" {
		t.Errorf("requests %+v", got)
	}
	if !fileEquals(t, modelFile(root, silero.SHA256+".bin"), h.body) {
		t.Error("the restarted file is not the model")
	}
}

func TestARangedAnswerFromAnotherOffsetIsRefused(t *testing.T) {
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Range", fmt.Sprintf("bytes 0-%d/%d", len(h.body)-1, len(h.body)))
		w.WriteHeader(http.StatusPartialContent)
		w.Write(h.body)
	})
	root := t.TempDir()
	silero := specModel(t, sileroID)
	put(t, root, sileroID, silero.SHA256+".bin.part", h.body[:5000])
	wantCategory(t, newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil), whisper.DownloadFailed)
}

func TestACorruptDownloadIsDiscardedAsVerificationFailed(t *testing.T) {
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		bad := append([]byte(nil), h.body...)
		bad[100] ^= 0xff
		w.Header().Set("Content-Length", strconv.Itoa(len(bad)))
		w.Write(bad)
	})
	root := t.TempDir()
	silero := specModel(t, sileroID)
	wantCategory(t, newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil), whisper.VerificationFailed)
	for _, name := range []string{".bin", ".bin.part"} {
		if _, err := os.Stat(modelFile(root, silero.SHA256+name)); err == nil {
			t.Errorf("%s was left", name)
		}
	}
}

func TestABodyLongerThanTheRegistrysSizeIsVerificationFailedAndNotKept(t *testing.T) {
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		w.Write(append(append([]byte(nil), h.body...), "extra"...))
	})
	root := t.TempDir()
	silero := specModel(t, sileroID)
	wantCategory(t, newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil), whisper.VerificationFailed)
	if _, err := os.Stat(modelFile(root, silero.SHA256+".bin.part")); err == nil {
		t.Error("an over-long body left a .part that would only meet the same body")
	}
}

func TestANotFoundIsDownloadFailedAndTheTokenHintAppearsOn401(t *testing.T) {
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) { http.Error(w, "no", http.StatusUnauthorized) })
	e := wantCategory(t, newWhisper(t, t.TempDir(), downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil), whisper.DownloadFailed)
	if !strings.Contains(e.Message, "HF_TOKEN") || !strings.Contains(e.Message, "401") {
		t.Errorf("message: %s", e.Message)
	}
}

func TestTheTokenGoesToTheEndpointsOriginOnly(t *testing.T) {
	cdn := newHub(t, serveRange)
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, cdn.URL+"/cdn/ggml-silero-v6.2.0.bin", http.StatusFound)
	})
	root := t.TempDir()
	if err := newWhisper(t, root, downloadOpts(h, whisper.WithHFToken("secret"))...).Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if got := h.requests(); len(got) != 1 || got[0].auth != "Bearer secret" {
		t.Errorf("hub: %+v", got)
	}
	if got := cdn.requests(); len(got) != 1 || got[0].auth != "" {
		t.Errorf("the CDN saw the token: %+v", got)
	}
}

func TestTheTokenSurvivesARedirectWithinTheEndpointsOrigin(t *testing.T) {
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		if !strings.Contains(r.URL.Path, "/moved/") {
			http.Redirect(w, r, h.URL+"/moved"+r.URL.Path, http.StatusFound)
			return
		}
		serveRange(h, w, r)
	})
	if err := newWhisper(t, t.TempDir(), downloadOpts(h, whisper.WithHFToken("secret"))...).Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	got := h.requests()
	if len(got) != 2 || got[0].auth != "Bearer secret" || got[1].auth != "Bearer secret" {
		t.Errorf("requests: %+v", got)
	}
}

func TestARedirectLoopEndsAsDownloadFailed(t *testing.T) {
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, h.URL+r.URL.Path, http.StatusFound)
	})
	err := newWhisper(t, t.TempDir(), downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil)
	if !errors.Is(err, whisper.DownloadFailed) {
		t.Fatalf("got %v", err)
	}
	if n := len(h.requests()); n > 10 {
		t.Errorf("%d requests: the redirects are not capped", n)
	}
}

func TestTheTokenComesFromHFTokenWhenNoOptionSetsIt(t *testing.T) {
	h := newHub(t, serveRange)
	t.Setenv("HF_TOKEN", "fromenv")
	w := newWhisper(t, t.TempDir(), whisper.WithHFEndpoint(h.URL+"/hub/"), whisper.WithOffline(false))
	if err := w.Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
	if got := h.requests(); len(got) != 1 || got[0].auth != "Bearer fromenv" {
		t.Errorf("requests: %+v", got)
	}
}

func TestATokenWithWhitespaceIsInvalidOptions(t *testing.T) {
	h := newHub(t, serveRange)
	err := newWhisper(t, t.TempDir(), downloadOpts(h, whisper.WithHFToken("a b"))...).Models().Download(context.Background(), sileroID, nil)
	wantCategory(t, err, whisper.InvalidOptions)
}

func TestARedirectFromHTTPSDownToHTTPIsRefused(t *testing.T) {
	plain := newHub(t, serveRange)
	tls := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, plain.URL+"/x/ggml-silero-v6.2.0.bin", http.StatusFound)
	}))
	defer tls.Close()
	realSilero(t)
	err := newWhisper(t, t.TempDir(), whisper.WithOffline(false), whisper.WithHFEndpoint(tls.URL), whisper.WithHTTPClient(tls.Client())).Models().Download(context.Background(), sileroID, nil)
	e := wantCategory(t, err, whisper.DownloadFailed)
	if !strings.Contains(e.Message, "https") {
		t.Errorf("message: %s", e.Message)
	}
	if len(plain.requests()) != 0 {
		t.Error("the plain server was reached")
	}
}

func TestAnEndpointThatIsNotHTTPIsRefused(t *testing.T) {
	err := newWhisper(t, t.TempDir(), whisper.WithOffline(false), whisper.WithHFEndpoint("file:///etc")).Models().Download(context.Background(), sileroID, nil)
	wantCategory(t, err, whisper.DownloadFailed)
}

func TestACancelledContextStopsTheDownloadAndKeepsThePart(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", strconv.Itoa(len(h.body)))
		w.Write(h.body[:200000])
		w.(http.Flusher).Flush()
		<-r.Context().Done() // the rest never comes
	})
	root := t.TempDir()
	// The client cancels once bytes have landed, so the .part exists whatever the timing.
	err := newWhisper(t, root, downloadOpts(h)...).Models().Download(ctx, sileroID, func(done, total int64) { cancel() })
	wantCategory(t, err, whisper.Aborted)
	if st, err := os.Stat(modelFile(root, specModel(t, sileroID).SHA256+".bin.part")); err != nil || st.Size() == 0 {
		t.Errorf("the .part was not kept: %v", err)
	}
}

func TestADownloadWaitsForTheModelLockAndAContextEndsTheWait(t *testing.T) {
	h := newHub(t, serveRange)
	root := t.TempDir()
	silero := specModel(t, sileroID)
	unlock := holdLock(t, put(t, root, sileroID, silero.SHA256+".lock", nil))
	ctx, cancel := context.WithTimeout(context.Background(), 300*time.Millisecond)
	defer cancel()
	wantCategory(t, newWhisper(t, root, downloadOpts(h)...).Models().Download(ctx, sileroID, nil), whisper.Timeout)
	if len(h.requests()) != 0 {
		t.Error("a download that never got the lock made a request")
	}
	unlock()
	if err := newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil); err != nil {
		t.Fatal(err)
	}
}

func TestAStalledTransferEndsAsDownloadFailedAndKeepsThePart(t *testing.T) {
	defer whisper.SetStallTimeout(300 * time.Millisecond)()
	h := newHub(t, func(h *hub, w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", strconv.Itoa(len(h.body)))
		w.Write(h.body[:100000])
		w.(http.Flusher).Flush()
		<-r.Context().Done() // the server goes quiet and keeps the connection open
	})
	root := t.TempDir()
	e := wantCategory(t, newWhisper(t, root, downloadOpts(h)...).Models().Download(context.Background(), sileroID, nil), whisper.DownloadFailed)
	if !strings.Contains(e.Message, "nothing received") {
		t.Errorf("message: %s", e.Message)
	}
	if st, err := os.Stat(modelFile(root, specModel(t, sileroID).SHA256+".bin.part")); err != nil || st.Size() != 100000 {
		t.Errorf("the .part: %v", err)
	}
}
