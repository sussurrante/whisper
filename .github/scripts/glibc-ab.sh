#!/usr/bin/env bash
# Informational (#38): does the glibc the same reference driver runs on change its Transcripts?
#   glibc-ab.sh <arch> <manylinux image digest>
# host.jsonl: the runner's glibc. alma.jsonl: the driver in almalinux:8 (glibc 2.28, a container).
# loader228.jsonl: the driver on the host through glibc 2.28's own loader and libraries copied
# out of the manylinux container (same cgroup, affinity and kernel; only glibc differs).
set -euo pipefail
arch=$1
digest=$2
cache="$HOME/.cache/sussurrante-whisper"
d=target-manylinux/release/reference_driver
args=(--cases spec/conformance/cases --fixtures spec/conformance/fixtures
  --registry spec/registry.json --goldens-root spec/conformance/goldens)

"$d" "${args[@]}" --out host.jsonl

docker run --rm -v "$PWD":/w -w /w -v "$cache":/root/.cache/sussurrante-whisper:ro -e HOME=/root \
  "almalinux:8@sha256:768bedc30fe0a536adb0a65d2eddb7caad364e514fbddd0ae9e026975f590342" \
  "$d" "${args[@]}" --out /w/alma.jsonl
python3 .github/scripts/compare-glibc-runs.py host.jsonl alma.jsonl | tee glibc-compare.txt || true

mkdir -p glibc228
docker run --rm -v "$PWD":/w -w /w "quay.io/pypa/manylinux_2_28_${arch}@${digest}" bash -c '
  for f in $(ldd "$1" | grep -o "/[^ ]*"); do cp -L "$f" glibc228/; done' _ "$d"
sudo chown -R "$USER" glibc228
loader=$(find glibc228 -name 'ld-linux-*' | head -1)
echo "loader: $loader"
"$loader" --library-path glibc228 "$PWD/$d" "${args[@]}" --out loader228.jsonl
python3 .github/scripts/compare-glibc-runs.py host.jsonl loader228.jsonl | tee glibc-loader-compare.txt || true
