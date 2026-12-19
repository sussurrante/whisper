#!/bin/sh
# Re-creates the compressed fixtures from the committed generated WAVs (FIXTURES.md).
# Needs ffmpeg 6.1.1 (the version the committed bytes were made with; ubuntu 24.04's apt
# package); with another version the bytes may differ, and `verify` says so.
#   encode-fixtures.sh <out-dir>     write the files
#   encode-fixtures.sh --verify      encode to a temp dir and compare with the committed files
set -eu
here=$(cd "$(dirname "$0")" && pwd)
verify=0
if [ "${1:-}" = "--verify" ]; then verify=1; out=$(mktemp -d); else out=${1:?usage: encode-fixtures.sh <out-dir> | --verify}; fi
mkdir -p "$out"
src="$here/tone_44k_stereo.wav"
# Bit-exact, metadata-free output, so the bytes are reproducible (the ogg serial included).
ff() { ffmpeg -nostdin -hide_banner -loglevel error -y -i "$src" -map_metadata -1 -fflags +bitexact -flags:a +bitexact "$@"; }
ff -c:a libmp3lame -b:a 128k "$out/tone_44k_stereo.mp3"
ff -c:a flac "$out/tone_44k_stereo.flac"
ff -c:a libvorbis -q:a 4 "$out/tone_44k_stereo.ogg"
ff -c:a aac -b:a 128k "$out/tone_44k_stereo.m4a"
ff -c:a libopus -b:a 96k "$out/tone_44k_stereo.opus"
# A truncated MP3: the first 24 000 bytes of the file above, cut inside a frame.
head -c 24000 "$out/tone_44k_stereo.mp3" > "$out/truncated.mp3"
# The same content under a wrong extension and under none: recognised by content.
cp "$out/tone_44k_stereo.mp3" "$out/mp3_named_wav.wav"
cp "$out/tone_44k_stereo.flac" "$out/flac_no_extension"
if [ "$verify" = 1 ]; then
  status=0
  for f in "$out"/*; do
    # libopus is not bit-stable across builds of the same ffmpeg version (CI's differs from
    # the committed bytes), so its output is not compared; the committed file stays the reference.
    case "$f" in *.opus) continue ;; esac
    cmp -s "$f" "$here/$(basename "$f")" || { echo "differs: $(basename "$f")"; status=1; }
  done
  rm -rf "$out"
  exit $status
fi
