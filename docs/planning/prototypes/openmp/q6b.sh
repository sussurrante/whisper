#!/usr/bin/env bash
cd "$(dirname "$0")"; OUT=results/q6b.jsonl; : > $OUT
D="docker run --rm -v $PWD/..:/p -w /p/openmp"
inf() { python3 -c "import json,sys; d=json.load(sys.stdin); print(d['diag']['infer_ms'])"; }
# reference: one process alone on the 4 cores
for v in off libomp gomp; do for r in 1 2; do
  j=$($D --cpuset-cpus=0,1,3,6 wsp-omp-php target-$v/release/wsp transcribe --model models/ggml-base.bin --options '{"threads":4}' fixtures/en_clean.wav 2>/dev/null | inf)
  echo "{\"test\":\"1 process x 4 threads alone, cpuset 0,1,3,6\",\"variant\":\"$v\",\"infer_ms\":$j}" >> $OUT; done; done
# 4x4, repeats, and libomp with KMP_BLOCKTIME=0 / gomp with OMP_WAIT_POLICY=passive
run4() { # label variant env
  for rep in 1 2 3; do
    for i in 1 2 3 4; do ( $D --cpuset-cpus=0,1,3,6 $3 wsp-omp-php target-$2/release/wsp transcribe --model models/ggml-base.bin --options '{"threads":4}' fixtures/en_clean.wav 2>/dev/null | inf > results/q6b-$i.txt ) & done; wait
    echo "{\"test\":\"4x4 cpuset 0,1,3,6 $1\",\"variant\":\"$2\",\"rep\":$rep,\"infer_ms\":[$(paste -sd, results/q6b-?.txt)]}" >> $OUT
  done; }
run4 "default env" libomp ""
run4 "default env" gomp ""
run4 "KMP_BLOCKTIME=0" libomp "-e KMP_BLOCKTIME=0"
run4 "OMP_WAIT_POLICY=passive" gomp "-e OMP_WAIT_POLICY=passive"
echo done > results/q6b.done
