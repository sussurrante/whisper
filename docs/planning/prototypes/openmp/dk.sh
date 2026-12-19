#!/usr/bin/env bash
# dk.sh <image> <cmd...>: run in a container with prototypes/ mounted at /p
img=$1; shift
docker run --rm -v "$(cd "$(dirname "$0")/.." && pwd)":/p -w /p/openmp "$img" "$@"
