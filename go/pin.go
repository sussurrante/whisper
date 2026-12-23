package whisper

import (
	"embed"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
)

// The pin file (ADR 0006, spec/schemas/core-pin.schema.json): the Native core version this module
// pins and, per target, the SHA-256 of the shared archive and of the files inside it. It is a
// release artefact (`cargo xtask release pin-file`) the maintainer copies to resources/core-pin.json
// at a release; never written by hand. There is no production override: a pin from the environment
// would remove the hash defence (and supply the repository and the tag) for whoever controls the
// environment. Tests and the conformance driver name a file through SUSSURRANTE_WHISPER_TEST_PIN,
// honoured only for an existing file under the system temp directory.
//
//go:embed resources
var resources embed.FS

const (
	pinEnv      = "SUSSURRANTE_WHISPER_TEST_PIN"
	embeddedPin = "resources/core-pin.json"
	cliName     = "sussurrante-whisper"
	semverPart  = `(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)`
)

var (
	semverRe   = regexp.MustCompile(`^` + semverPart + `$`)
	tagRe      = regexp.MustCompile(`^core-v` + semverPart + `$`)
	repoRe     = regexp.MustCompile(`^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$`)
	targetIDRe = regexp.MustCompile(`^[a-z0-9_.-]+$`)
	assetRe    = regexp.MustCompile(`^sussurrante-whisper-core-[0-9.]+-[a-z0-9_.-]+\.tar\.gz$`)
	hashRe     = regexp.MustCompile(`^[0-9a-f]{64}$`)
	fileNameRe = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]*$`)
)

// libraryFor is the cdylib's file name for a target id.
func libraryFor(targetID string) string {
	if strings.HasPrefix(targetID, "macos-") {
		return "libsussurrante_whisper.dylib"
	}
	return "libsussurrante_whisper.so"
}

// texts are shipped but not pinned: never executed.
var texts = []string{"LICENSE", "THIRD_PARTY_NOTICES"}

type pinnedTarget struct {
	asset  string
	sha256 string
	size   int64
	files  map[string]string // unpacked file name => SHA-256 (the cdylib and the CLI)
}

type pin struct {
	coreVersion string
	tag         string
	repository  string
	targets     map[string]pinnedTarget
}

// testPinPath is the file SUSSURRANTE_WHISPER_TEST_PIN names, when it is an existing file under the
// system temp directory.
func testPinPath() (string, bool) {
	env := os.Getenv(pinEnv)
	if env == "" {
		return "", false
	}
	real, err := filepath.EvalSymlinks(env)
	if err != nil {
		return "", false
	}
	temp, err := filepath.EvalSymlinks(os.TempDir())
	if err != nil {
		return "", false
	}
	if st, err := os.Stat(real); err != nil || !st.Mode().IsRegular() {
		return "", false
	}
	if !strings.HasPrefix(real, strings.TrimRight(temp, "/")+"/") {
		return "", false
	}
	return real, true
}

func loadPin() (*pin, error) {
	if path, ok := testPinPath(); ok {
		raw, err := os.ReadFile(path)
		if err != nil {
			return nil, NewError(Internal, "the Native core pin file "+path+" cannot be read: "+err.Error())
		}
		return parsePin(raw)
	}
	raw, err := resources.ReadFile(embeddedPin)
	if err != nil {
		return nil, NewError(Internal, "this module carries no Native core pin file (resources/core-pin.json): a release has one, a development checkout does not")
	}
	return parsePin(raw)
}

func parsePin(raw []byte) (*pin, error) {
	bad := func(why string) error {
		return NewError(Internal, "the Native core pin file is not a valid pin: "+why)
	}
	var doc struct {
		Schema      *int   `json:"schema"`
		CoreVersion string `json:"core_version"`
		Tag         string `json:"tag"`
		Repository  string `json:"repository"`
		Targets     map[string]struct {
			Shared *struct {
				Asset  string            `json:"asset"`
				SHA256 string            `json:"sha256"`
				Size   int64             `json:"size"`
				Files  map[string]string `json:"files"`
			} `json:"shared"`
		} `json:"targets"`
	}
	if err := json.Unmarshal(raw, &doc); err != nil {
		return nil, NewError(Internal, "the Native core pin file is not valid JSON: "+err.Error())
	}
	if doc.Schema == nil || *doc.Schema != 1 {
		return nil, bad("schema must be 1")
	}
	if !semverRe.MatchString(doc.CoreVersion) {
		return nil, bad("core_version must be x.y.z")
	}
	if !tagRe.MatchString(doc.Tag) {
		return nil, bad("tag must be core-v<x.y.z> (a dry-run tag is never a release)")
	}
	if !repoRe.MatchString(doc.Repository) || strings.Contains(doc.Repository, "..") {
		return nil, bad("repository must be owner/name")
	}
	if len(doc.Targets) == 0 {
		return nil, bad("targets must not be empty")
	}
	p := &pin{coreVersion: doc.CoreVersion, tag: doc.Tag, repository: doc.Repository, targets: map[string]pinnedTarget{}}
	for id, t := range doc.Targets {
		if !targetIDRe.MatchString(id) || t.Shared == nil {
			return nil, bad(fmt.Sprintf("target '%s' has no shared archive", id))
		}
		a := t.Shared
		if !assetRe.MatchString(a.Asset) || strings.Contains(a.Asset, "..") {
			return nil, bad(id + ": asset is not a core archive name")
		}
		if !hashRe.MatchString(a.SHA256) || a.Size < 1 {
			return nil, bad(id + ": sha256 or size is wrong")
		}
		if len(a.Files) == 0 {
			return nil, bad(id + ": files must not be empty")
		}
		for name, h := range a.Files {
			if !fileNameRe.MatchString(name) || strings.Contains(name, "..") || !hashRe.MatchString(h) {
				return nil, bad(fmt.Sprintf("%s: files has a bad entry '%s'", id, name))
			}
		}
		lib := libraryFor(id)
		if _, ok := a.Files[cliName]; !ok {
			return nil, bad(fmt.Sprintf("%s: files must hold the cdylib (%s) and the CLI (%s)", id, lib, cliName))
		}
		if _, ok := a.Files[lib]; !ok {
			return nil, bad(fmt.Sprintf("%s: files must hold the cdylib (%s) and the CLI (%s)", id, lib, cliName))
		}
		p.targets[id] = pinnedTarget{asset: a.Asset, sha256: a.SHA256, size: a.Size, files: a.Files}
	}
	return p, nil
}

// forTarget is the shared archive's pin for a target; a target the pin lacks is platform_unsupported.
func (p *pin) forTarget(id string) (pinnedTarget, error) {
	t, ok := p.targets[id]
	if !ok {
		ids := make([]string, 0, len(p.targets))
		for k := range p.targets {
			ids = append(ids, k)
		}
		sort.Strings(ids)
		return pinnedTarget{}, NewError(PlatformUnsupported, fmt.Sprintf("this module pins no Native core for %s (it pins: %s)", id, strings.Join(ids, ", ")))
	}
	return t, nil
}

// assetURL is <base>/<repository>/releases/download/<tag>/<asset>; the base may carry a path.
func (p *pin) assetURL(base string, t pinnedTarget) string {
	return strings.TrimRight(base, "/") + "/" + p.repository + "/releases/download/" + p.tag + "/" + t.asset
}
