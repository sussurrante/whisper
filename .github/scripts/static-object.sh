#!/usr/bin/env bash
# Runs inside the manylinux_2_28 container, after linux-release.sh (#39, ADR 0006). The core's
# one partially linked object (`libwsp_engine.a`, made by whisper-sys's build script) is
# checked, shown to go red when made the wrong way, and shown not to capture another library's
# GOMP_* calls. It leaves the object in /w/static-out for the almalinux:8 job to link.
set -euxo pipefail
cd /w
git config --global --add safe.directory '*'
. /w/.github/scripts/ensure-rust.sh
export CARGO_TARGET_DIR=/w/target-manylinux
r=/w/target-manylinux/release
# Built by linux-release.sh already (same inputs, so the engine is not built twice).
cargo build --locked --release -p sussurrante-whisper-reference-driver
out=$(dirname "$(ls -t "$r"/build/sussurrante-whisper-sys*/out/wsp_inputs.txt "$r"/build/sussurrante-whisper-sys*/*/out/wsp_inputs.txt 2>/dev/null | head -1)")
test -f "$out/libwsp_engine.a"

# 1. Green: only the shim's C symbols are global; nothing of libomp, the engine or libstdc++ is
# left undefined (so the final link can bring no GOMP_* capture and no GLIBCXX requirement).
cargo xtask core check-static-object --inputs "$out/wsp_inputs.txt" "$out/libwsp_engine.a"
nm -P "$out/libwsp_engine.a" | awk '$2 !~ /^[a-z]$/ && $2 != "U"' | tee /w/static-globals.txt
# The linked reference driver: glibc floor, no GLIBCXX/CXXABI, no exported OpenMP symbol.
cargo xtask core check-linux-binary --glibc-floor 2.28 "$r/reference_driver"
readelf -d "$r/reference_driver" | grep NEEDED
if readelf -V "$r/reference_driver" | grep -E 'GLIBCXX|CXXABI'; then echo "GLIBCXX requirement"; exit 1; fi

# 2. Red: the checker rejects objects built the wrong way (and passes the shipped way again).
cargo xtask core relink-static-object --inputs "$out/wsp_inputs.txt" --variant shipped --out /w/relink/shipped
for v in no-localize no-libomp no-runtime; do
  if cargo xtask core relink-static-object --inputs "$out/wsp_inputs.txt" --variant "$v" --out "/w/relink/$v" 2>&1 | tee "/w/relink-$v.log"; then
    echo "the checker did not go red for $v"; exit 1
  fi
  grep -q "relink-static-object: $v:" "/w/relink-$v.log"
done

# 3. Behaviour: a library linked against libgomp, in the same executable as our object. Its
# GOMP_parallel must bind to libgomp. With the object linked without localization it binds to
# the executable's copy of libomp (research/rust-static-link.md, measured).
mkdir -p /w/gomp && cd /w/gomp
cat > foo.c <<'C'
#include <omp.h>
int foo(void) { int n = 0;
#pragma omp parallel reduction(+:n)
  n += 1;
  return n; }
C
cat > main.c <<'C'
#include <stdio.h>
int foo(void);
int wsp_shim_openmp_team_size(int);
int main(void) { printf("foo=%d wsp=%d\n", foo(), wsp_shim_openmp_team_size(0)); return 0; }
C
gcc -shared -fPIC -fopenmp -o libfoo.so foo.c
binds() { # <archive dir> -> the object GOMP_parallel of libfoo binds to
  gcc -o app main.c -L"$1" -lwsp_engine -L. -lfoo -lm -lpthread -ldl
  LD_LIBRARY_PATH=. LD_DEBUG=bindings ./app 2>&1 | grep -E "binding file ./libfoo.so.* symbol .GOMP_parallel" | head -1 | tee /dev/stderr
}
shipped=$(binds /w/relink/shipped)
echo "$shipped" | grep -q 'libgomp.so.1'
if echo "$shipped" | grep -q 'to ./app'; then echo 'GOMP_parallel was captured'; exit 1; fi
captured=$(binds /w/relink/no-localize)
echo "$captured" | grep -q 'to ./app'
cd /w

# 4. The object for the almalinux:8 / GCC 8 job.
mkdir -p /w/static-out
cp "$out/libwsp_engine.a" /w/static-out/
