#!/usr/bin/env bash
# Builds three whisper.cpp v1.9.6 variants for the determinism matrix.
set -euo pipefail
SRC="$(dirname "$0")/whisper.cpp"
common=(-DCMAKE_BUILD_TYPE=Release -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_SERVER=OFF -DWHISPER_SDL2=OFF)
# 1. native: compiler tuned to this host (-march=native)
cmake -S "$SRC" -B build-native "${common[@]}" -DGGML_NATIVE=ON
# 2. release: upstream's release recipe (runtime-selected CPU variants, OpenMP)
cmake -S "$SRC" -B build-release "${common[@]}" -DGGML_NATIVE=OFF -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON
# 3. release-noomp: same recipe, without OpenMP (ggml's own thread pool)
cmake -S "$SRC" -B build-release-noomp "${common[@]}" -DGGML_NATIVE=OFF -DGGML_BACKEND_DL=ON -DGGML_CPU_ALL_VARIANTS=ON -DGGML_OPENMP=OFF
for b in build-native build-release build-release-noomp; do cmake --build "$b" -j 16 --target whisper-cli; done
# BACKEND_DL variants are MODULE libs not pulled by whisper-cli: build all
for b in build-release build-release-noomp; do cmake --build "$b" -j 16; done
