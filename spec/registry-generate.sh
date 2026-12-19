#!/usr/bin/env bash
# Regenerates spec/registry.json from the Hugging Face tree API at the pinned
# revisions. SHA-256 and size are `lfs.oid` / `lfs.size` from that API, never
# upstream's SHA-1 list. Needs curl and jq. Bumping a revision is a deliberate,
# reviewed act: edit it below, rerun, commit the diff.
set -euo pipefail

WCPP_REV=5359861c739e955e79d9a303bcbc70fb988958b1   # ggerganov/whisper.cpp
VAD_REV=9ffd54a1e1ee413ddf265af9913beaf518d1639b    # ggml-org/whisper-vad
HF=${HF_ENDPOINT:-https://huggingface.co}
out="$(dirname "$0")/registry.json"

tree() { curl -fsS "$HF/api/models/$1/tree/$2"; }

{
  tree ggerganov/whisper.cpp "$WCPP_REV" | jq --arg rev "$WCPP_REV" '
    [ .[] | select(.type == "file" and (.path | test("^ggml-.*\\.bin$"))) | {
        id: (.path | sub("^ggml-"; "") | sub("\\.bin$"; "")),
        kind: "transcription", family: "whisper", format: "ggml",
        quantisation: (.path | capture("-(?<q>q[0-9]_[01])\\.bin$").q // "none"),
        multilingual: (.path | test("\\.en(-|\\.bin)") | not),
        source: {repo: "ggerganov/whisper.cpp", revision: $rev, file: .path},
        size: .lfs.size, sha256: .lfs.oid, licence: "MIT" } ] | sort_by(.id)'
  tree ggml-org/whisper-vad "$VAD_REV" | jq --arg rev "$VAD_REV" '
    [ .[] | select(.type == "file" and (.path | test("^ggml-silero-.*\\.bin$"))) | {
        id: (.path | sub("^ggml-"; "") | sub("\\.bin$"; "")),
        kind: "vad", family: "silero", format: "ggml", quantisation: "none",
        multilingual: true,
        source: {repo: "ggml-org/whisper-vad", revision: $rev, file: .path},
        size: .lfs.size, sha256: .lfs.oid, licence: "MIT" } ] | sort_by(.id)'
} | jq -s '{schema: 1, default: "base", models: (.[0] + .[1])}' > "$out"
echo "wrote $out"
