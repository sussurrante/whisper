#!/usr/bin/env bash
cd "$(dirname "$0")"
for v in off libomp gomp; do for p in rust cli; do ./matrix.sh $v $p; done
  docker run --rm -v $PWD/..:/p -w /p/openmp wsp-omp-php bash -c "./matrix.sh $v ffi"; done
echo done > results/matrix.done
