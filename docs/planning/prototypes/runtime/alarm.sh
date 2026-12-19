#!/bin/sh
# usage: alarm.sh <mode> <handler> <alarm_s> <model> <file> [threads]; docker image wsp-php-ffi (ubuntu:24.04 + php8.3-cli), pinned to E-cores 12-19
P=docs/planning/prototypes
docker run --rm --cpuset-cpus=12-19 -v $P:/p:ro wsp-php-ffi sh -c "php /p/runtime/alarm.php /p/native-core/target/release/libwsp_native.so /p/determinism/models/$4 /p/native-core/fixtures/$5 ${6:-2} $3 $1 $2 2>&1; echo EXIT=\$? end=\$(date +%s.%N)"
