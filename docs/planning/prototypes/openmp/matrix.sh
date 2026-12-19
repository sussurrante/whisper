#!/usr/bin/env bash
# Output-identity matrix. Usage: matrix.sh <variant: off|libomp|gomp> <path: rust|cli|ffi> ; writes results/id-<variant>/<path>-<model>-<fx>-t<N>.json
set -u; V=$1; PA=$2; D=results/id-$V; mkdir -p $D
T=target-$V/release; LIB=$T/libwsp_native.so
run() { # model fx t out
  local O="{\"threads\":$3}"
  case $PA in
    rust) $T/examples/rustlib models/ggml-$1.bin fixtures/$2 "$O" > $4 2>/dev/null;;
    cli)  $T/wsp transcribe --model models/ggml-$1.bin --options "$O" fixtures/$2 > $4 2>/dev/null;;
    ffi)  php php/harness.php $LIB path models/ggml-$1.bin fixtures/$2 "$O" > $4 2>/dev/null;;
  esac
}
for m in base tiny; do for fx in en_clean.wav en_clean_44k_stereo.mp3; do for t in 1 2 4; do
  run $m $fx $t $D/$PA-$m-${fx%%.*}-t$t.json
done; done; done
run base en_long_3m.wav 4 $D/$PA-base-en_long_3m-t4.json
