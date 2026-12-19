#!/bin/bash
# Item 4a: peak RSS via /usr/bin/time -v, wsp CLI, pinned to E-cores 12-19, 4 threads
P=docs/planning/prototypes
W=$P/native-core/target/release/wsp
declare -A M=( [tiny]=$P/determinism/models/ggml-tiny.bin [base]=$P/determinism/models/ggml-base.bin [base-q5_1]=$P/determinism/models/ggml-base-q5_1.bin [large-v3-turbo]=$P/native-core/models-extra/ggml-large-v3-turbo.bin )
run() { # label, args...
  label=$1; shift
  /usr/bin/time -f "$label wall=%e user=%U sys=%S maxrss_kb=%M" taskset -c 12-19 "$@" 2>&1 >/dev/null | grep -E "maxrss_kb"
}
for m in tiny base base-q5_1 large-v3-turbo; do
  for i in 1 2 3; do run "load model=$m" $W load --model ${M[$m]}; done
  reps=3; [ $m = large-v3-turbo ] && reps=2
  for i in $(seq $reps); do run "wav11s model=$m" $W transcribe --model ${M[$m]} --options '{"threads":4}' $P/native-core/fixtures/en_clean.wav; done
done
