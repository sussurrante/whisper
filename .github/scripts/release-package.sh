#!/usr/bin/env bash
# Host side of a release build (#40): THIRD_PARTY_NOTICES from the pinned sources, then the two
# archives and their checksums, from what the build staged.
# Usage: release-package.sh <target> <linux|macos> <version> <stage-dir> <rust-notices.md> <out-dir>
set -euxo pipefail
target=$1; platform=$2; version=$3; stage=$4; rust_notices=$5; out=$6
cache=${SUSSURRANTE_WHISPER_CACHE_DIR:-$HOME/.cache/sussurrante-whisper}
omp=$(sed -n 's/^version = //p' core/whisper-sys/libomp.pin)
commit=$(sed -n 's/^commit = //p' core/whisper-sys/engine.pin)
work=$(mktemp -d)
tar -xJOf "$cache/libomp/$omp/openmp-$omp.src.tar.xz" "openmp-$omp.src/LICENSE.TXT" > "$work/libomp-LICENSE.TXT"
cp "$cache/engine/$commit/LICENSE" "$work/engine-LICENSE"
x() { cargo run --locked --quiet -p xtask -- "$@"; }
x release notices --kind shared --platform "$platform" --native core/notices/native.md \
  --rust "$rust_notices" --lock Cargo.lock \
  --libomp-license "$work/libomp-LICENSE.TXT" --engine-license "$work/engine-LICENSE" --out "$work/THIRD_PARTY_NOTICES"
x release notices --kind static --platform "$platform" --native core/notices/native.md \
  --libomp-license "$work/libomp-LICENSE.TXT" --engine-license "$work/engine-LICENSE" --out "$work/THIRD_PARTY_NOTICES.static"
lib=$(ls "$stage"/libsussurrante_whisper.*)
x release package --kind shared --version "$version" --target "$target" \
  --cli "$stage/sussurrante-whisper" --cdylib "$lib" --license LICENSE --notices "$work/THIRD_PARTY_NOTICES" --out "$out"
x release package --kind static --version "$version" --target "$target" \
  --object "$stage/libwsp_engine.a" --license LICENSE --notices "$work/THIRD_PARTY_NOTICES.static" --out "$out"
(cd "$out" && shasum -a 256 ./*.tar.gz | sed "s| \./| |" > "SHA256SUMS-$target" && cat "SHA256SUMS-$target")
