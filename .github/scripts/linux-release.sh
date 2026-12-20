#!/usr/bin/env bash
# Runs inside the manylinux_2_28 container (ADR 0005): the shipping Linux toolchain. Builds the
# release CLI and cdylib, enforces the glibc floor by symbol versions, and and builds the reference driver
# that the host job runs against the goldens another job blessed on a native runner (#38). Never run it on a dev machine.
set -euxo pipefail
cd /w
git config --global --add safe.directory '*'
if ! command -v cargo >/dev/null 2>&1; then
  # rustup-init at a fixed version, checked against its published SHA-256 (not the moving
  # sh.rustup.rs script).
  case "$(uname -m)" in
    x86_64) sum=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c ;;
    aarch64) sum=e3853c5a252fca15252d07cb23a1bdd9377a8c6f3efa01531109281ae47f841c ;;
  esac
  curl --proto '=https' --tlsv1.2 -sSfo /tmp/rustup-init \
    "https://static.rust-lang.org/rustup/archive/1.28.2/$(uname -m)-unknown-linux-gnu/rustup-init"
  echo "$sum  /tmp/rustup-init" | sha256sum -c -
  chmod +x /tmp/rustup-init
  /tmp/rustup-init -y --profile minimal
fi
. "$HOME/.cargo/env"
export CARGO_TARGET_DIR=/w/target-manylinux
gcc --version | head -1
rustc -V
cargo xtask core fetch --model tiny
cargo build --locked --release -p sussurrante-whisper-cli -p sussurrante-whisper-cdylib
r=/w/target-manylinux/release
cargo xtask core check-linux-binary --glibc-floor 2.28 "$r/sussurrante-whisper" "$r/libsussurrante_whisper.so"
# The symbol, linkage and CPU checks on the release binaries. The 12-minute byte-identity test
# (OpenMP on against off) is ignored here: native-core runs it, and conformance below judges this
# toolchain's driver against the goldens.
cargo test --locked --release -p sussurrante-whisper-cli --test openmp --test cpu
# The reference driver of the same toolchain: the host job judges it against the goldens, where
# ffmpeg is installed (the container has none, and the External decoder cases need it).
cargo build --locked --release -p sussurrante-whisper-reference-driver
