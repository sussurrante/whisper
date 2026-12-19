#!/usr/bin/env bash
# Consumer check for the mirror binary CI builds once per run (#41): it must serve a fake
# model through HF_ENDPOINT, cut a transfer short (`truncate_after`), serve the ranged resume,
# and the resumed file must match the registry's SHA-256. Usage: mirror-smoke.sh <mirror-binary>
set -euo pipefail
bin=$(realpath "$1")
work=$(mktemp -d)
trap 'kill "${pid:-}" 2>/dev/null || true; rm -rf "$work"' EXIT

mkdir -p "$work/cases/models"
cat > "$work/cases/models/smoke_cut.json" <<'JSON'
{"id":"smoke_cut","spec":"conformance.md#the-fake-mirror","since":"1.0","op":"download",
 "options":{"model":"tiny"},"mirror":{"truncate_after":1000},"expect":{"ok":true}}
JSON
"$bin" --fake "$work/tree" --cases "$work/cases" --port 0 > "$work/out.txt" &
pid=$!
for _ in $(seq 50); do grep -q '^HF_ENDPOINT=' "$work/out.txt" 2>/dev/null && break; sleep 0.1; done
base=$(sed -n 's/^HF_ENDPOINT=//p' "$work/out.txt")
[ -n "$base" ] || { echo "mirror did not start"; cat "$work/out.txt"; exit 1; }

read -r repo rev file sha size < <(python3 -c '
import json,sys
m=json.load(open(sys.argv[1]))["models"][0]; s=m["source"]
print(s["repo"],s["revision"],s["file"],m["sha256"],m["size"])' "$work/tree/registry.json")
url="$base/case/smoke_cut/$repo/resolve/$rev/$file"

# The whole script is also bounded by the caller (`timeout 120`).
# 1. The first transfer is interrupted: curl fails, and holds fewer bytes than the file.
if curl -sS --max-time 10 --fail -o "$work/model.part" "$url"; then echo "expected an interrupted transfer"; exit 1; fi
got=$(stat -c %s "$work/model.part")
[ "$got" = 1000 ] || { echo "expected 1000 bytes before the cut, got $got"; exit 1; }
# 2. The resume from there is a 206 and completes the file.
code=$(curl -sS --max-time 10 -o "$work/rest" -w '%{http_code}' -H "Range: bytes=$got-" "$url")
[ "$code" = 206 ] || { echo "resume answered $code, expected 206"; exit 1; }
cat "$work/rest" >> "$work/model.part"
# 3. The completed file has the registry's size and SHA-256.
[ "$(stat -c %s "$work/model.part")" = "$size" ]
echo "$sha  $work/model.part" | sha256sum -c -
# 4. The log shows the interrupted fetch and the ranged resume.
log=$(curl -sS --max-time 10 "$base/_log/smoke_cut")
echo "$log"
[ "$(echo "$log" | wc -l)" = 2 ]
echo "$log" | tail -1 | grep -q '"status":206'
echo "mirror smoke test passed"
