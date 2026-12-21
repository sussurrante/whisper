#!/usr/bin/env bash
# macOS arm64 (#39, ADR 0006): the partially linked object. Only the shim's C symbols are global
# (`ld -r -exported_symbols_list`, or `nmedit -s` if that leaves globals: the build log says
# which), the checker goes red on objects linked the wrong way, and the reference driver that
# links the object loads only system libraries and exports no OpenMP symbol.
# Usage: static-object-macos.sh <release-dir>
set -euxo pipefail
r=${1:?release directory}
# shellcheck disable=SC2012
inputs=$(ls -t "$r"/build/sussurrante-whisper-sys*/out/wsp_inputs.txt "$r"/build/sussurrante-whisper-sys*/*/out/wsp_inputs.txt 2>/dev/null | head -1 || true)
out=$(dirname "$inputs")
cargo xtask core check-static-object --inputs "$inputs" "$out/libwsp_engine.a"
nm -m "$out/libwsp_engine.a" | grep -v 'non-external' | grep -v undefined | tee static-globals.txt
cargo xtask core relink-static-object --inputs "$inputs" --variant shipped --out relink/shipped
for v in no-localize no-libomp; do
  if cargo xtask core relink-static-object --inputs "$inputs" --variant "$v" --out "relink/$v" 2>&1 | tee "relink-$v.log"; then
    echo "the checker did not go red for $v"; exit 1
  fi
  grep -q "relink-static-object: $v:" "relink-$v.log"
done
d=$r/reference_driver
otool -L "$d"
bad=$(otool -L "$d" | tail -n +2 | awk '{print $1}' | grep -v -E '^/usr/lib/[A-Za-z0-9_.+-]+\.dylib$' || true)
[ -z "$bad" ] || { echo "links unexpected libraries: $bad"; exit 1; }
if otool -L "$d" | grep -E 'libomp|Accelerate'; then exit 1; fi
if dyld_info -exports "$d" | grep -E '(^|[ \t])_*(omp_|kmp_|kmpc_|GOMP_|ompt_)'; then echo "OpenMP symbols exported"; exit 1; fi
