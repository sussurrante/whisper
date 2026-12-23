#!/usr/bin/env bash
# The Rust crate on a CPU below the target's ISA baseline (#61, #25's addendum): the static object
# is part of the user's binary, so its C and C++ initialisers run before `main`, before `load()` can
# check the CPU. The probe binary (`cpu_probe`, linked against the crate) must still start and get
# `cpu_unsupported` from `load()`, never SIGILL. Run under QEMU user mode.
#
#   rust-cpu-probe.sh <qemu binary> <cpu below the baseline> <cpu_probe binary>
#
# Two controls make the result evidence. Positive: `-cpu max` meets the baseline, so the same
# binary reaches the file and says `model_missing` (a probe that fails for another reason would
# pass the second half). Negative: a few lines of C that execute an instruction of the baseline
# must die with SIGILL under `-cpu <below>`, or the emulated CPU does not trap what it lacks and
# "no SIGILL" proves nothing.
set -euo pipefail
qemu=${1:?qemu binary}
below=${2:?cpu model below the baseline}
probe=${3:?cpu_probe binary}

control=$(mktemp -d)
trap 'rm -rf "$control"' EXIT
case "$(uname -m)" in
  x86_64)
    cat >"$control/c.c" <<'C'
int main(void) {
  /* vpaddd on ymm registers: AVX2, in the x86-64 baseline of the target */
  __asm__ volatile("vpaddd %%ymm0, %%ymm0, %%ymm0" ::: "ymm0");
  return 0;
}
C
    cc -O1 -static "$control/c.c" -o "$control/c" ;;
  aarch64)
    cat >"$control/c.c" <<'C'
int main(void) {
  /* sdot: the dot product instruction of the arm64 baseline (armv8.2-a+dotprod) */
  __asm__ volatile(".arch armv8.2-a+dotprod\n sdot v0.4s, v1.16b, v2.16b" ::: "v0");
  return 0;
}
C
    cc -O1 -static "$control/c.c" -o "$control/c" ;;
  *) echo "no control for $(uname -m)" >&2; exit 1 ;;
esac
"$qemu" -cpu max "$control/c"
set +e
"$qemu" -cpu "$below" "$control/c"
status=$?
set -e
if [ "$status" -eq 0 ]; then
  echo "control: an instruction of the baseline ran under -cpu $below: the emulated CPU does not trap, the probe proves nothing" >&2
  exit 1
fi
echo "control: the baseline instruction dies under -cpu $below (exit $status)"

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
