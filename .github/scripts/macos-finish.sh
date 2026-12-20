#!/usr/bin/env bash
# macOS arm64 release binaries (ADR 0005): strip, then ad-hoc re-sign (stripping invalidates the
# linker's signature), then verify what ships: architecture, deployment target, signature, and
# that nothing but system libraries is linked. Usage: macos-finish.sh <release-dir>
set -euxo pipefail
r=${1:?release directory}
cli=$r/sussurrante-whisper
lib=$r/libsussurrante_whisper.dylib
strip -x "$cli"
strip -x "$lib"
codesign -s - -f "$cli" "$lib"
for f in "$cli" "$lib"; do
  codesign --verify --strict --verbose=2 "$f"
  codesign -dvv "$f" 2>&1 | grep -E 'Signature=adhoc|flags=.*adhoc' || { echo "$f is not ad-hoc signed"; exit 1; }
  [ "$(lipo -archs "$f")" = arm64 ] || { echo "$f is not arm64 only"; exit 1; }
  vtool -show-build "$f" | tee /dev/stderr | grep -E 'minos 11\.0$' || { echo "$f: deployment target is not 11.0"; exit 1; }
  # Only system libraries under /usr/lib (libSystem, libc++, and libiconv, which Rust's std
  # links), never libomp or a framework such as Accelerate.
  bad=$(otool -L "$f" | tail -n +2 | awk '{print $1}' | grep -v -E '^(/usr/lib/[A-Za-z0-9_.+-]+\.dylib|@rpath/libsussurrante_whisper\.dylib)$' || true)
  [ -z "$bad" ] || { echo "$f links unexpected libraries: $bad"; exit 1; }
  otool -L "$f" | grep -E 'libomp|Accelerate' && { echo "$f links libomp or Accelerate"; exit 1; }
  # No OpenMP symbol is exported (the export trie) or imported (undefined) (ADR 0004).
  if { dyld_info -exports "$f"; nm -u "$f"; } | grep -E '(^|[ \t])_*(omp_|kmp_|kmpc_|GOMP_|ompt_)'; then echo "$f exposes OpenMP symbols"; exit 1; fi
  echo "exports of $f:"; dyld_info -exports "$f" | tail -n +3
done
"$cli" info
