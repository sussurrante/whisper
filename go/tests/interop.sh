#!/usr/bin/env bash
# The Native core install is shared with the PHP SDK (ADR 0006, #62): a core one SDK installed is
# loaded by the other, both ways, through the same <cache>/core/<version>/<target>/. Run from anywhere:
#
#   PHP=/usr/bin/php go/tests/interop.sh        # PHP with ext-ffi and `composer install` done in php/
#
# It packs the built core (cargo xtask release dev-release) as a never-published release, serves it from
# the fake mirror, and checks both directions with that release's pin (SUSSURRANTE_WHISPER_TEST_PIN, honoured
# only for a file under the temp directory). Needs `cargo build -p sussurrante-whisper-cdylib -p
# sussurrante-whisper-cli` and `cargo xtask core fetch` (the base model and the fixtures).
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
php=${PHP:-php}
work=$(mktemp -d)
trap 'kill "${pid:-}" 2>/dev/null || true; rm -rf "$work"' EXIT
cd "$root"

cargo build --locked -q -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli
eval "$(cargo xtask release dev-release --out "$work/release" | sed -n 's/^\(core_dir\|pin\)=\(.*\)$/\1="\2"/p')"
cp "$pin" "$work/core-pin.json"
export SUSSURRANTE_WHISPER_TEST_PIN="$work/core-pin.json"
cargo xtask mirror --core-dir "$core_dir" > "$work/mirror.txt" &
pid=$!
for _ in $(seq 100); do grep -q '^listening ' "$work/mirror.txt" 2>/dev/null && break; sleep 0.1; done
mirror=$(sed -n 's/^listening //p' "$work/mirror.txt")
[ -n "$mirror" ] || { echo "the mirror did not start"; cat "$work/mirror.txt"; exit 1; }
model=${SUSSURRANTE_WHISPER_CACHE_DIR:-$HOME/.cache/sussurrante-whisper}/models/ggml-base.bin
audio=$root/spec/conformance/fixtures/silence_5s.wav

echo "== PHP installs, Go loads and transcribes"
"$php" "$root/php/bin/sussurrante-whisper" install --cache-root="$work/a" --mirror="$mirror"
(cd "$root/go" && WHISPER_INTEROP_CACHE="$work/a" CGO_ENABLED=0 go test -count=1 -run '^TestLoadsACoreInstalledByAnotherSDK$' -v . | grep -E '^(--- |ok|FAIL|PASS)')

echo "== Go installs, PHP verifies, loads and transcribes"
(cd "$root/go" && CGO_ENABLED=0 go run ./cmd/sussurrante-whisper install --cache-root "$work/b" --mirror "$mirror")
"$php" "$root/php/bin/sussurrante-whisper" status --cache-root="$work/b"
"$php" -d ffi.enable=1 -r '
require $argv[1] . "/php/vendor/autoload.php";
$w = Sussurrante\Whisper\Whisper::create(adapter: "ffi", cacheRoot: $argv[2]);
$t = $w->transcribe($argv[3], model: $argv[4], language: "en", threads: 1);
if ($t->durationMs !== 5000) { fwrite(STDERR, "unexpected transcript\n"); exit(1); }
echo "php transcribed through the core Go installed: ", $t->diagnostics["adapter"], " ", $t->diagnostics["core_version"], "\n";
' "$root" "$work/b" "$audio" "$model"
echo "interop: both directions pass"
