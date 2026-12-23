#!/usr/bin/env bash
# Runs inside almalinux:8 (#39): the system GCC 8.5, no C++ compiler, no static libstdc++. It
# links the prebuilt object (made in manylinux by GCC 14) into the reference driver, as a
# user's `cargo build` would (SUSSURRANTE_WHISPER_LIB_PATH, ADR 0006), then runs that driver
# and, for comparison, the manylinux-built one on the same glibc 2.28. The Rust crate's conformance
# driver and its CPU probe (#61) are linked the same way, so the public crate is proven to link
# with GCC 8 as well; the CI job runs them on the host.
set -euxo pipefail
dnf install -y gcc
gcc --version | head -1 | grep -E 'gcc \(GCC\) 8\.'
if command -v g++ || command -v c++ || command -v cmake; then echo "a C++ toolchain is installed"; exit 1; fi
cd /w
. /w/.github/scripts/ensure-rust.sh
export CARGO_TARGET_DIR=/w/target-alma
export SUSSURRANTE_WHISPER_LIB_PATH=/w/static-out
cargo build --locked --release -p sussurrante-whisper-reference-driver -p sussurrante-whisper-rust-driver
args=(--cases spec/conformance/cases --fixtures spec/conformance/fixtures
  --registry spec/registry.json --goldens-root spec/conformance/goldens)
export HOME=/root
/w/target-alma/release/reference_driver "${args[@]}" --out /w/alma-static.jsonl
/w/target-manylinux/release/reference_driver "${args[@]}" --out /w/alma-manylinux.jsonl
