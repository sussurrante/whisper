package whisper_test

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"testing"

	whisper "github.com/sussurrante/whisper-go"
)

// specErrors reads spec/errors.json by repository path, as the Rust crate's tests do: a category
// added to the specification fails here until the package has it.
func specErrors(t *testing.T) (map[string]string, map[string]bool) {
	t.Helper()
	raw, err := os.ReadFile(filepath.Join("..", "spec", "errors.json"))
	if err != nil {
		t.Skipf("spec/errors.json is not next to the module (split checkout): %v", err)
	}
	var doc struct {
		Categories []struct{ Code, Group string }
	}
	if err := json.Unmarshal(raw, &doc); err != nil {
		t.Fatal(err)
	}
	groups := map[string]string{}
	seen := map[string]bool{}
	for _, c := range doc.Categories {
		groups[c.Code] = c.Group
		seen[c.Group] = true
	}
	return groups, seen
}

func TestEveryCategoryOfTheSpecificationIsKnownWithItsGroup(t *testing.T) {
	groups, _ := specErrors(t)
	all := whisper.Categories()
	if len(all) != len(groups) {
		t.Fatalf("the package has %d categories, the specification %d", len(all), len(groups))
	}
	for _, c := range all {
		want, ok := groups[string(c)]
		if !ok {
			t.Errorf("%q is not in spec/errors.json", c)
			continue
		}
		if string(c.Group()) != want {
			t.Errorf("%q: group %q, specification says %q", c, c.Group(), want)
		}
	}
}

func TestErrorsIsMatchesTheCategoryAndTheGroup(t *testing.T) {
	err := whisper.NewError(whisper.ModelMissing, "no such model")
	wrapped := errors.Join(errors.New("context"), err)
	if !errors.Is(wrapped, whisper.ModelMissing) {
		t.Error("errors.Is(err, ModelMissing) is false")
	}
	if !errors.Is(wrapped, whisper.GroupModel) {
		t.Error("errors.Is(err, GroupModel) is false")
	}
	if errors.Is(wrapped, whisper.Timeout) || errors.Is(wrapped, whisper.GroupNativeCore) {
		t.Error("errors.Is matched another category or group")
	}
	var e *whisper.Error
	if !errors.As(wrapped, &e) || e.Category != whisper.ModelMissing || e.Message != "no such model" {
		t.Errorf("errors.As gave %+v", e)
	}
}

func TestAnUnknownWireCodeIsInternal(t *testing.T) {
	if got := whisper.CategoryFromCode("from_the_future"); got != whisper.Internal {
		t.Errorf("an unknown code is %q", got)
	}
	if got := whisper.CategoryFromCode("timeout"); got != whisper.Timeout {
		t.Errorf("timeout is %q", got)
	}
}
