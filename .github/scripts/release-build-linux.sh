#!/usr/bin/env bash
# The release build of the Linux targets, inside the manylinux_2_28 container (ADR 0005): the
# CLI and the cdylib that ship, the partially linked object (libwsp_engine.a) the static
# archive holds, and the reference driver that seals (#40). The floor is enforced on the
# binaries that ship. Tests are not repeated here: ci.yml's linux-release job runs them.
# Stages everything in /w/stage. Never run it on a dev machine.
set -euxo pipefail
cd /w
git config --global --add safe.directory '*'
. /w/.github/scripts/ensure-rust.sh
export CARGO_TARGET_DIR=/w/target-manylinux
gcc --version | head -1
rustc -V
cargo xtask core fetch --model tiny
cargo build --locked --release -p sussurrante-whisper-cli -p sussurrante-whisper-cdylib \
  --message-format=json-render-diagnostics > /w/build.json
r=$CARGO_TARGET_DIR/release
cargo xtask core check-linux-binary --glibc-floor 2.28 "$r/sussurrante-whisper" "$r/libsussurrante_whisper.so"
cargo build --locked --release -p sussurrante-whisper-reference-driver
out=$(python3 /w/.github/scripts/find-static-object.py /w/build.json)
rm -rf /w/stage && mkdir -p /w/stage
cp "$r/sussurrante-whisper" "$r/libsussurrante_whisper.so" "$r/reference_driver" "$out/libwsp_engine.a" /w/stage/
