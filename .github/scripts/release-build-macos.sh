#!/usr/bin/env bash
# The release build of macOS arm64 (ADR 0005): the CLI and the cdylib, stripped and ad-hoc
# re-signed and checked by macos-finish.sh, the object for the static archive, and the
# reference driver that seals (#40). Stages everything in ./stage.
set -euxo pipefail
cargo xtask core fetch --model tiny
cargo build --locked --release -p sussurrante-whisper-cli -p sussurrante-whisper-cdylib \
  --message-format=json-render-diagnostics > build.json
.github/scripts/macos-finish.sh target/release
cargo build --locked --release -p sussurrante-whisper-reference-driver
out=$(python3 .github/scripts/find-static-object.py build.json)
rm -rf stage && mkdir -p stage
cp target/release/sussurrante-whisper target/release/libsussurrante_whisper.dylib target/release/reference_driver "$out/libwsp_engine.a" stage/
