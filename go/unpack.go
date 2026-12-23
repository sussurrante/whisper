package whisper

import (
	"bufio"
	"bytes"
	"compress/gzip"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"
)

// Extracting a Native core archive (ADR 0006). The archive's SHA-256 is checked before this runs,
// so this is defence in depth, and it is as strict as the PHP SDK's reader: the archives are flat
// tarballs of regular files, and anything else is refused, not skipped. No path traversal, no
// absolute or nested name, no symlink, hard link, device, fifo, directory or extended header
// (archive/tar would fold PAX and GNU long names in silently, so the 512-byte blocks are read
// here), no duplicate name (compared without case), and caps on the size of a file, the total and
// the entry count. Files are created 0600 whatever the archive or the umask says (the installer
// sets the final modes), never through a path entry that already exists, and the data must end
// at the end marker: zero padding only, so a second gzip member or appended bytes are refused. A
// refusal removes what was written.

const (
	tarBlock   = 512
	maxPadding = 1024 * 1024
)

var refusedTypes = map[byte]string{
	'1': "a hard link", '2': "a symlink", '3': "a device", '4': "a device", '5': "a directory", '6': "a fifo",
	'x': "an extended header", 'g': "an extended header", 'L': "an extended header", 'K': "an extended header",
	'S': "a sparse file",
}

type unpacker struct {
	maxFile, maxTotal int64
	maxEntries        int
}

func defaultUnpacker() unpacker {
	return unpacker{maxFile: 256 << 20, maxTotal: 512 << 20, maxEntries: 16}
}

func refuse(why string) error {
	return NewError(CoreVerificationFailed, "the Native core archive is refused: "+why)
}

// unpack extracts archive into the existing, empty directory dest and returns the names written, sorted.
func (u unpacker) unpack(archive, dest string) (names []string, err error) {
	defer func() {
		if err != nil {
			for _, n := range names {
				os.Remove(filepath.Join(dest, n))
			}
			names = nil
		}
	}()
	f, err := os.Open(archive)
	if err != nil {
		return nil, refuse(archive + " cannot be opened")
	}
	defer f.Close()
	br := bufio.NewReader(f)
	if magic, _ := br.Peek(2); !bytes.Equal(magic, []byte{0x1f, 0x8b}) {
		return nil, refuse(archive + " is not a gzip file")
	}
	gz, err := gzip.NewReader(br)
	if err != nil {
		return nil, refuse(archive + " cannot be opened as gzip")
	}
	gz.Multistream(false)
	seen := map[string]bool{}
	var total int64
	for {
		header, err := readBlock(gz)
		if err != nil {
			return names, err
		}
		if header == nil {
			return names, refuse("the archive is truncated: it has no end marker")
		}
		if allZero(header) {
			if err := requireNothingAfterTheEnd(gz); err != nil {
				return names, err
			}
			if len(seen) == 0 {
				return names, refuse("the archive has no entries")
			}
			// Multistream is off: a second gzip member (or any byte after the first) is still there.
			if _, err := br.Peek(1); err == nil {
				return names, refuse("there is data after the end marker (another gzip member, or bytes appended)")
			}
			break
		}
		if len(seen) >= u.maxEntries {
			return names, refuse(fmt.Sprintf("the archive has more than %d entries", u.maxEntries))
		}
		name, typ, size, err := parseHeader(header)
		if err != nil {
			return names, err
		}
		label := name
		if label == "" {
			label = "(empty name)"
		}
		if why, ok := refusedTypes[typ]; ok {
			return names, refuse(fmt.Sprintf("entry '%s' is %s: only regular files are accepted", label, why))
		}
		if typ != '0' {
			return names, refuse(fmt.Sprintf("entry '%s' has the unsupported type '%02x'", label, typ))
		}
		if !fileNameRe.MatchString(name) || strings.Contains(name, "..") {
			return names, refuse(fmt.Sprintf("entry '%s' is not a flat file name (no path, no traversal)", label))
		}
		folded := strings.ToLower(name)
		if seen[folded] {
			return names, refuse(fmt.Sprintf("entry '%s' appears twice (names are compared without case: a case-insensitive filesystem would merge them)", name))
		}
		seen[folded] = true
		if size > u.maxFile || total+size > u.maxTotal {
			return names, refuse(fmt.Sprintf("entry '%s' (%d bytes) is over the size cap", name, size))
		}
		total += size
		// Never through an existing entry: O_EXCL does not follow a planted symlink.
		out, err := os.OpenFile(filepath.Join(dest, name), os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o600)
		if err != nil {
			return names, NewError(CacheUnusable, "cannot create "+filepath.Join(dest, name)+": "+err.Error())
		}
		names = append(names, name)
		werr := copyEntry(gz, out, size, name)
		if cerr := out.Close(); werr == nil && cerr != nil {
			werr = NewError(InsufficientDiskSpace, "writing "+filepath.Join(dest, name)+" failed (disk full?)")
		}
		if werr != nil {
			return names, werr
		}
	}
	sort.Strings(names)
	return names, nil
}

func copyEntry(gz io.Reader, out *os.File, size int64, name string) error {
	for left := size; left > 0; left -= tarBlock {
		block, err := readBlock(gz)
		if err != nil {
			return err
		}
		if block == nil {
			return refuse(fmt.Sprintf("the archive is truncated inside '%s'", name))
		}
		part := block[:min(left, tarBlock)]
		if _, err := out.Write(part); err != nil {
			return NewError(InsufficientDiskSpace, "writing "+out.Name()+" failed (disk full?)")
		}
	}
	return nil
}

// readBlock reads a whole block, or nil at the end of the data; a partial block is a truncation.
func readBlock(r io.Reader) ([]byte, error) {
	buf := make([]byte, tarBlock)
	n, err := io.ReadFull(r, buf)
	switch {
	case n == 0:
		if err != nil && err != io.EOF {
			return nil, refuse("the archive's gzip stream is damaged: " + err.Error())
		}
		return nil, nil
	case err == io.ErrUnexpectedEOF && n < tarBlock:
		return nil, refuse("the archive is truncated inside a block")
	case err != nil:
		return nil, refuse("the archive's gzip stream is damaged: " + err.Error())
	}
	return buf, nil
}

func allZero(b []byte) bool {
	for _, c := range b {
		if c != 0 {
			return false
		}
	}
	return true
}

// requireNothingAfterTheEnd: past the end marker only zero padding is allowed, and not much of it.
func requireNothingAfterTheEnd(r io.Reader) error {
	seen := 0
	buf := make([]byte, 8192)
	for {
		n, err := r.Read(buf)
		seen += n
		if !allZero(buf[:n]) || seen > maxPadding {
			return refuse("there is data after the end marker (another gzip member, or bytes appended)")
		}
		if err == io.EOF {
			return nil
		}
		if err != nil {
			return refuse("the archive's gzip stream is damaged: " + err.Error())
		}
	}
}

// parseHeader returns the name, the type flag and the size of a header block.
func parseHeader(h []byte) (name string, typ byte, size int64, err error) {
	field := string(h[148:156])
	stored, perr := strconv.ParseInt(strings.TrimRight(field, "\x00 "), 8, 64)
	var sum int64
	for i, c := range h {
		if i >= 148 && i < 156 {
			sum += 32
		} else {
			sum += int64(c)
		}
	}
	trimmed := strings.TrimRight(field, "\x00 ")
	if trimmed == "" || strings.Trim(trimmed, "01234567") != "" || perr != nil || stored != sum {
		return "", 0, 0, refuse("a header has a bad checksum")
	}
	name = strings.TrimRight(string(h[0:100]), "\x00")
	if len(name) == 100 {
		return "", 0, 0, refuse("an entry name fills the whole 100-byte field: it may be cut")
	}
	if !allZero(h[345:500]) {
		return "", 0, 0, refuse(fmt.Sprintf("entry '%s' has a ustar name prefix: names must be flat", name))
	}
	sizeField := strings.TrimRight(string(h[124:136]), "\x00 ")
	if sizeField == "" || strings.Trim(sizeField, "01234567") != "" {
		return "", 0, 0, refuse(fmt.Sprintf("entry '%s' has a size field that is not plain octal", name))
	}
	size, perr = strconv.ParseInt(sizeField, 8, 64)
	if perr != nil {
		return "", 0, 0, refuse(fmt.Sprintf("entry '%s' has a size field that is not plain octal", name))
	}
	return name, h[156], size, nil
}
