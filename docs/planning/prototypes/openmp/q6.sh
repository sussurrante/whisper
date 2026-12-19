#!/usr/bin/env bash
# Oversubscription. Output: results/q6.jsonl
cd "$(dirname "$0")"; OUT=results/q6.jsonl; : > $OUT
D="docker run --rm -v $PWD/..:/p -w /p/openmp"
one() { # label docker-opts variant threads
  local j=$($D $2 wsp-omp-php target-$3/release/wsp transcribe --model models/ggml-base.bin --options "{\"threads\":$4}" fixtures/en_clean.wav 2>/dev/null | python3 -c "import json,sys; d=json.load(sys.stdin); print(d['diag']['infer_ms'])")
  echo "{\"limit\":\"$1\",\"variant\":\"$3\",\"threads\":$4,\"infer_ms\":$j}" >> $OUT
}
for v in off libomp gomp; do for t in 1 2 4 8; do one cpuset2 "--cpuset-cpus=0,1" $v $t; done; done
for v in off libomp gomp; do for t in 2 4 8; do one cpus2 "--cpus=2" $v $t; done; done
# 4 concurrent processes x 4 threads on 4 physical cores
for v in off libomp gomp; do
  S=$(date +%s.%N); for i in 1 2 3 4; do ( $D --cpuset-cpus=0,1,3,6 wsp-omp-php target-$v/release/wsp transcribe --model models/ggml-base.bin --options '{"threads":4}' fixtures/en_clean.wav 2>/dev/null | python3 -c "import json,sys; d=json.load(sys.stdin); print(d['diag']['infer_ms'])" > results/q6-4x4-$v-$i.txt ) & done; wait
  E=$(date +%s.%N); echo "{\"limit\":\"4x4 on cpuset 0,1,3,6 (4 containers sharing the cpuset)\",\"variant\":\"$v\",\"infer_ms\":[$(paste -sd, results/q6-4x4-$v-*.txt)],\"wall_s\":$(echo "$E - $S" | bc)}" >> $OUT
done
echo done > results/q6.done
