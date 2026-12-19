#!/bin/bash
# Item 2: poll timestamps + abort latency via dlopen of libwsp_native.so (C driver ./polls), 4 threads, en_long_3m.wav,
# pinned to cpus 0,5,10,11 (two P-cores incl. SMT siblings; bench in item 1 used the other P-cores concurrently).
P=docs/planning/prototypes
L=$P/native-core/target/release/libwsp_native.so; F=$P/native-core/fixtures/en_long_3m.wav
run() { echo "{\"model\":\"$1\",\"case\":\"$2\",\"args\":\"$4 $5\",\"out\":$(taskset -c 0,5,10,11 ./polls $L $3 $F 4 $4 $5)}"; }
BASE=$P/determinism/models/ggml-base.bin; LG=$P/native-core/models-extra/ggml-large-v3-turbo.bin
for i in 1 2 3; do run base full $BASE -1; done
for i in 1 2; do
  run base abort_in_decode_100ms $BASE 100
  run base abort_first_poll_plus_1s $BASE -1 1000   # abort_ms=-1 + after_first
  run base abort_first_poll_plus_10s $BASE -1 10000
done
run large-v3-turbo abort_in_decode_100ms $LG 100
run large-v3-turbo abort_first_poll_plus_2s $LG -1 2000
run large-v3-turbo abort_first_poll_plus_60s $LG -1 60000
run large-v3-turbo full $LG -1
