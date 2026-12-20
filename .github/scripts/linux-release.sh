#!/usr/bin/env bash
# Runs inside the manylinux_2_28 container (ADR 0005): the shipping Linux toolchain. Builds the
# release CLI and cdylib, enforces the glibc floor by symbol versions, and checks conformance
# against the goldens another job blessed on a native runner (#38). Never run it on a dev machine.
set -euxo pipefail
cd /w
git config --global --add safe.directory '*'
if ! command -v cargo >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
. "$HOME/.cargo/env"
export CARGO_TARGET_DIR=/w/target-manylinux
gcc --version | head -1
rustc -V
cargo xtask core fetch --model tiny
cargo build --locked --release -p sussurrante-whisper-cli -p sussurrante-whisper-cdylib
r=/w/target-manylinux/release
cargo xtask core check-linux-binary --glibc-floor 2.28 "$r/sussurrante-whisper" "$r/libsussurrante_whisper.so"
cargo test --locked --release -p sussurrante-whisper-cli --test openmp --test cpu -- --include-ignored
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ -d "spec/conformance/goldens/$v/$TARGET" ]; then
  cargo xtask conformance core --check
else
  echo "no goldens for $TARGET yet: the native job blesses them"
fi
