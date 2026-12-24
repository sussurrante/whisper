package main

import (
	"bytes"
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestUsageAndUnknownCommands(t *testing.T) {
	var out, errOut bytes.Buffer
	if code := run(context.Background(), nil, &out, &errOut); code != 2 || !strings.Contains(errOut.String(), "usage") {
		t.Errorf("%d %q", code, errOut.String())
	}
	errOut.Reset()
	if code := run(context.Background(), []string{"frobnicate"}, &out, &errOut); code != 2 || !strings.Contains(errOut.String(), "unknown command") {
		t.Errorf("%d %q", code, errOut.String())
	}
}

func TestStatusWithoutAUsablePinSaysSo(t *testing.T) {
	pin := filepath.Join(t.TempDir(), "core-pin.json")
	if err := os.WriteFile(pin, []byte("{}"), 0o600); err != nil {
		t.Fatal(err)
	}
	t.Setenv("SUSSURRANTE_WHISPER_TEST_PIN", pin)
	var out, errOut bytes.Buffer
	code := run(context.Background(), []string{"status", "--cache-root", t.TempDir()}, &out, &errOut)
	if code != 1 || !strings.Contains(out.String(), "unpinned") || !strings.Contains(out.String(), "pin file") {
		t.Errorf("%d %q %q", code, out.String(), errOut.String())
	}
	out.Reset()
	if code := run(context.Background(), []string{"install", "--cache-root", t.TempDir()}, &out, &errOut); code != 1 || !strings.Contains(errOut.String(), "pin file") {
		t.Errorf("%d %q %q", code, out.String(), errOut.String())
	}
}

func runCLI(t *testing.T, args ...string) (code int, out, errOut string) {
	t.Helper()
	var o, e bytes.Buffer
	code = run(context.Background(), args, &o, &e)
	return code, o.String(), e.String()
}

func TestModelsListsTheRegistryAndTheDefault(t *testing.T) {
	root := t.TempDir()
	code, out, errOut := runCLI(t, "models", "--cache-root", root)
	if code != 0 || errOut != "" {
		t.Fatalf("%d %q", code, errOut)
	}
	for _, want := range []string{"base ", "missing", "silero-v6.2.0", "default model: base"} {
		if !strings.Contains(out, want) {
			t.Errorf("%q is not in:\n%s", want, out)
		}
	}
	// The default model is a setting of its own.
	_, out, _ = runCLI(t, "models", "list", "--cache-root", root, "--default-model", "tiny")
	if !strings.Contains(out, "default model: tiny") {
		t.Errorf("%s", out)
	}
}

func TestModelsPruneRemovesAStaleFileAndSaysSo(t *testing.T) {
	root := t.TempDir()
	stale := filepath.Join(root, "models", "retired", strings.Repeat("0", 64)+".bin")
	os.MkdirAll(filepath.Dir(stale), 0o777)
	os.WriteFile(stale, []byte("old"), 0o666)
	code, out, errOut := runCLI(t, "models", "prune", "--cache-root", root)
	if code != 0 || !strings.Contains(out, "retired/"+strings.Repeat("0", 64)+".bin") || errOut != "" {
		t.Errorf("%d %q %q", code, out, errOut)
	}
	if _, err := os.Stat(stale); !os.IsNotExist(err) {
		t.Error("the stale file is still there")
	}
}

func TestModelsOfAnUnknownIDAndAnOfflineDownloadFailWithTheirCategory(t *testing.T) {
	root := t.TempDir()
	if code, _, errOut := runCLI(t, "models", "verify", "nope", "--cache-root", root); code != 1 || !strings.Contains(errOut, "unknown_model") {
		t.Errorf("%d %q", code, errOut)
	}
	if code, _, errOut := runCLI(t, "models", "download", "base", "--cache-root", root, "--offline"); code != 1 || !strings.Contains(errOut, "offline") {
		t.Errorf("%d %q", code, errOut)
	}
	if code, _, errOut := runCLI(t, "models", "download", "--cache-root", root); code != 2 || !strings.Contains(errOut, "usage") {
		t.Errorf("%d %q", code, errOut)
	}
}

func TestDoctorReportsEveryPieceAndFailsWhereTheCoreIsNotUsable(t *testing.T) {
	t.Setenv("SUSSURRANTE_WHISPER_TEST_PIN", "")
	code, out, _ := runCLI(t, "doctor", "--cache-root", t.TempDir())
	for _, want := range []string{"cache root:", "native core:", "default model: base (missing)", "external decoder:"} {
		if !strings.Contains(out, want) {
			t.Errorf("%q is not in:\n%s", want, out)
		}
	}
	if code != 1 {
		t.Errorf("exit %d with no installed core", code)
	}
}

func TestTranscribeNeedsAFileAndUsesTheDefaultModel(t *testing.T) {
	root := t.TempDir()
	if code, _, errOut := runCLI(t, "transcribe", "--cache-root", root); code != 2 || !strings.Contains(errOut, "usage") {
		t.Errorf("%d %q", code, errOut)
	}
	// No --model: the default model, which is not cached here, so it is model_missing and names it.
	code, _, errOut := runCLI(t, "transcribe", "--cache-root", root, "x.wav")
	if code != 1 || !strings.Contains(errOut, "model_missing") || !strings.Contains(errOut, "'base'") {
		t.Errorf("%d %q", code, errOut)
	}
	code, _, errOut = runCLI(t, "transcribe", "--cache-root", root, "--model", "nope", "x.wav")
	if code != 1 || !strings.Contains(errOut, "unknown_model") {
		t.Errorf("%d %q", code, errOut)
	}
}
