package whisper

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

const sha = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"

func TestParsePinAcceptsTheSpecificationsExample(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join("..", "spec", "schemas", "examples", "core-pin", "valid", "one_target.json"))
	if err != nil {
		t.Skip(err)
	}
	p, err := parsePin(raw)
	if err != nil {
		t.Fatal(err)
	}
	if p.coreVersion != "0.1.0" || p.tag != "core-v0.1.0" || p.repository != "sussurrante/whisper" {
		t.Errorf("%+v", p)
	}
	pt, err := p.forTarget("macos-arm64")
	if err != nil || pt.asset != "sussurrante-whisper-core-0.1.0-macos-arm64.tar.gz" || pt.size != 5242880 || len(pt.files) != 2 {
		t.Errorf("%+v %v", pt, err)
	}
	if got := p.assetURL("https://github.com/", pt); got != "https://github.com/sussurrante/whisper/releases/download/core-v0.1.0/"+pt.asset {
		t.Error(got)
	}
	if _, err := p.forTarget("linux-x86_64-v3"); code(err) != PlatformUnsupported {
		t.Errorf("a target the pin lacks is platform_unsupported: %v", err)
	}
}

func TestParsePinRefusesWhatTheSchemaRefuses(t *testing.T) {
	// Every invalid example of the specification is refused (they are the schema's own tests).
	files, _ := filepath.Glob(filepath.Join("..", "spec", "schemas", "examples", "core-pin", "invalid", "*.json"))
	if len(files) == 0 {
		t.Skip("no spec examples next to the module")
	}
	for _, f := range files {
		raw, _ := os.ReadFile(f)
		p, err := parsePin(raw)
		if strings.Contains(f, "extra_key") || strings.Contains(f, "static") || strings.Contains(f, "missing_static") {
			// Keys the package does not read (the static archive) are not its business.
			_ = p
			continue
		}
		if err == nil {
			t.Errorf("%s was accepted", filepath.Base(f))
		} else if code(err) != Internal {
			t.Errorf("%s: %v", filepath.Base(f), err)
		}
	}
}

func TestADryRunTagIsNeverARelease(t *testing.T) {
	doc := `{"schema":1,"core_version":"1.0.0","tag":"core-v1.0.0-dryrun","repository":"a/b","targets":{"macos-arm64":{"shared":{"asset":"sussurrante-whisper-core-1.0.0-macos-arm64.tar.gz","sha256":"` + sha + `","size":1,"files":{"libsussurrante_whisper.dylib":"` + sha + `","sussurrante-whisper":"` + sha + `"}}}}}`
	if _, err := parsePin([]byte(doc)); err == nil || !strings.Contains(err.Error(), "dry-run") {
		t.Errorf("%v", err)
	}
}

func TestTheTestPinIsHonouredOnlyUnderTheTempDirectory(t *testing.T) {
	dir := t.TempDir()
	good := filepath.Join(dir, "pin.json")
	os.WriteFile(good, []byte("{}"), 0o600)
	t.Setenv(pinEnv, good)
	if got, ok := testPinPath(); !ok {
		t.Error("a pin under the temp directory is refused")
	} else if r, _ := filepath.EvalSymlinks(good); got != r {
		t.Errorf("%s != %s", got, r)
	}
	home, _ := os.UserHomeDir()
	t.Setenv(pinEnv, filepath.Join(home, ".bashrc"))
	if _, ok := testPinPath(); ok {
		t.Error("a pin outside the temp directory is honoured: that would be a production override")
	}
}

func TestADevelopmentCheckoutHasNoPin(t *testing.T) {
	t.Setenv(pinEnv, "")
	if _, err := loadPin(); err == nil || !strings.Contains(err.Error(), "pin file") {
		t.Errorf("the embedded resources hold no core-pin.json before a release: %v", err)
	}
}
