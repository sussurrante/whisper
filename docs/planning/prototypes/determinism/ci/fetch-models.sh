#!/usr/bin/env bash
# Downloads the four models at the pinned HF commit and verifies SHA-256.
set -euo pipefail
C=5359861c739e955e79d9a303bcbc70fb988958b1
mkdir -p models
while read -r name sha; do
  curl -sfL -o "models/ggml-$name.bin" "https://huggingface.co/ggerganov/whisper.cpp/resolve/$C/ggml-$name.bin"
  echo "$sha  models/ggml-$name.bin" | shasum -a 256 -c -
done <<'LIST'
tiny be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21
tiny-q5_1 818710568da3ca15689e31a743197b520007872ff9576237bda97bd1b469c3d7
base 60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe
base-q5_1 422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898
LIST
