package main

import (
	"bytes"
	"context"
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

func TestStatusOfADevelopmentCheckoutSaysItHasNoPin(t *testing.T) {
	t.Setenv("SUSSURRANTE_WHISPER_TEST_PIN", "")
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
