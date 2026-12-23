package whisper

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

type entry struct {
	name, body string
	typeflag   byte
	pax        bool
}

func makeTar(t *testing.T, entries ...entry) []byte {
	t.Helper()
	var raw bytes.Buffer
	tw := tar.NewWriter(&raw)
	for _, e := range entries {
		flag := e.typeflag
		if flag == 0 {
			flag = tar.TypeReg
		}
		h := &tar.Header{Name: e.name, Typeflag: flag, Mode: 0o644, Size: int64(len(e.body)), Format: tar.FormatPAX}
		if e.pax {
			h.PAXRecords = map[string]string{"comment": "x"}
		}
		if flag == tar.TypeSymlink || flag == tar.TypeLink {
			h.Linkname, h.Size = "/etc/passwd", 0
		}
		if flag == tar.TypeDir {
			h.Size = 0
		}
		if err := tw.WriteHeader(h); err != nil {
			t.Fatal(err)
		}
		if h.Size > 0 {
			tw.Write([]byte(e.body))
		}
	}
	tw.Close()
	return raw.Bytes()
}

func gz(t *testing.T, b []byte) []byte {
	var out bytes.Buffer
	w := gzip.NewWriter(&out)
	w.Write(b)
	w.Close()
	return out.Bytes()
}

func unpackBytes(t *testing.T, data []byte, u unpacker) (dir string, names []string, err error) {
	t.Helper()
	dir = t.TempDir()
	archive := filepath.Join(t.TempDir(), "a.tar.gz")
	os.WriteFile(archive, data, 0o600)
	names, err = u.unpack(archive, dir)
	return
}

func TestUnpackAFlatArchive(t *testing.T) {
	data := gz(t, makeTar(t, entry{name: "sussurrante-whisper", body: "cli"}, entry{name: "libsussurrante_whisper.so", body: strings.Repeat("x", 1000)}, entry{name: "LICENSE", body: "mit"}))
	dir, names, err := unpackBytes(t, data, defaultUnpacker())
	if err != nil {
		t.Fatal(err)
	}
	if strings.Join(names, ",") != "LICENSE,libsussurrante_whisper.so,sussurrante-whisper" {
		t.Errorf("%v", names)
	}
	b, _ := os.ReadFile(filepath.Join(dir, "libsussurrante_whisper.so"))
	if len(b) != 1000 {
		t.Errorf("%d bytes", len(b))
	}
	if st, _ := os.Stat(filepath.Join(dir, "LICENSE")); st.Mode().Perm() != 0o600 {
		t.Errorf("files are created 0600 whatever the archive says: %v", st.Mode())
	}
}

func TestUnpackRefusesHostileArchivesAndLeavesNothingBehind(t *testing.T) {
	good := entry{name: "ok", body: "fine"}
	cases := map[string][]entry{
		"a symlink":           {good, {name: "link", typeflag: tar.TypeSymlink}},
		"a hard link":         {{name: "hard", typeflag: tar.TypeLink}},
		"a directory":         {{name: "dir/", typeflag: tar.TypeDir}},
		"not a flat file":     {{name: "sub/file", body: "x"}},
		"traversal":           {{name: "../escape", body: "x"}},
		"appears twice":       {good, {name: "OK", body: "other"}},
		"an extended header":  {{name: "ok", body: "x", pax: true}},
		"may be cut":          {{name: strings.Repeat("n", 120), body: "x"}},
		"more than 2 entries": {good, {name: "b", body: "b"}, {name: "c", body: "c"}},
	}
	for want, entries := range cases {
		dir, names, err := unpackBytes(t, gz(t, makeTar(t, entries...)), unpacker{maxFile: 1 << 20, maxTotal: 1 << 20, maxEntries: 2})
		if code(err) != CoreVerificationFailed || !strings.Contains(err.Error(), want) {
			t.Errorf("%s: %v", want, err)
		}
		if left, _ := os.ReadDir(dir); len(left) != 0 || names != nil {
			t.Errorf("%s: left %v %v", want, left, names)
		}
	}
}

func TestUnpackRefusesSizeCapsAndMalformedStreams(t *testing.T) {
	u := unpacker{maxFile: 10, maxTotal: 15, maxEntries: 16}
	if _, _, err := unpackBytes(t, gz(t, makeTar(t, entry{name: "big", body: strings.Repeat("x", 11)})), u); code(err) != CoreVerificationFailed || !strings.Contains(err.Error(), "size cap") {
		t.Errorf("file cap: %v", err)
	}
	if _, _, err := unpackBytes(t, gz(t, makeTar(t, entry{name: "a", body: "123456789"}, entry{name: "b", body: "123456789"})), u); code(err) != CoreVerificationFailed {
		t.Errorf("total cap: %v", err)
	}
	flat := makeTar(t, entry{name: "ok", body: "fine"})
	cases := map[string][]byte{
		"not a gzip file":     []byte("hello"),
		"another gzip member": append(gz(t, flat), gz(t, []byte("more"))...),
		"truncated":           gz(t, flat[:len(flat)-1024-300]),
		"no entries":          gz(t, make([]byte, 1024)),
		"appended bytes":      gz(t, append(append([]byte{}, flat...), []byte("appended")...)),
		"bad checksum":        gz(t, func() []byte { c := append([]byte{}, flat...); c[0] ^= 1; return c }()),
	}
	for name, data := range cases {
		if _, _, err := unpackBytes(t, data, defaultUnpacker()); code(err) != CoreVerificationFailed {
			t.Errorf("%s: %v", name, err)
		}
	}
	// Control: the unmodified archive is fine, so the refusals above are about their defects.
	if _, _, err := unpackBytes(t, gz(t, flat), defaultUnpacker()); err != nil {
		t.Errorf("control: %v", err)
	}
}
