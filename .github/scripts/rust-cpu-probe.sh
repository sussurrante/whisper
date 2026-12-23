#!/usr/bin/env bash
# The Rust crate on a CPU below the target's ISA baseline (#61, #25's addendum): the static object
# is part of the user's binary, so its C and C++ initialisers run before `main`, before `load()` can
# check the CPU. The probe binary (`cpu_probe`, linked against the crate) must still start and get
# `cpu_unsupported` from `load()`, never SIGILL. Run under QEMU user mode.
#
#   rust-cpu-probe.sh <qemu binary> <cpu below the baseline> <cpu_probe binary>
#
# Positive control first: `-cpu max` meets the baseline, so the same binary reaches the file and
# says `model_missing`; without it, a probe that fails for another reason would pass the second half.
set -euo pipefail
qemu=${1:?qemu binary}
below=${2:?cpu model below the baseline}
probe=${3:?cpu_probe binary}

full=$("$qemu" -cpu max "$probe")
if [ "$full" != model_missing ]; then
  echo "control: under -cpu max the probe said '$full', expected model_missing" >&2
  exit 1
fi

set +e
refused=$("$qemu" -cpu "$below" "$probe")
status=$?
set -e
if [ "$status" -ne 0 ] || [ "$refused" != cpu_unsupported ]; then
  echo "under -cpu $below the probe exited $status and said '$refused', expected cpu_unsupported (exit 132 or 4 is SIGILL)" >&2
  exit 1
fi
echo "ok: -cpu max gives model_missing, -cpu $below gives cpu_unsupported (no SIGILL before main)"
