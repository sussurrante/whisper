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
  # Only libSystem and libc++ (system libraries), never libomp or Accelerate.
  bad=$(otool -L "$f" | tail -n +2 | awk '{print $1}' | grep -v -E '^(/usr/lib/libSystem\.B\.dylib|/usr/lib/libc\+\+\.1\.dylib|/usr/lib/libc\+\+abi\.dylib|@rpath/libsussurrante_whisper\.dylib)$' || true)
  [ -z "$bad" ] || { echo "$f links unexpected libraries: $bad"; exit 1; }
  # No OpenMP symbol is exported or imported (ADR 0004).
  if nm -g "$f" | grep -E ' (_?omp_|_?kmp_|___kmp|_?GOMP_|_?ompt_)'; then echo "$f exposes OpenMP symbols"; exit 1; fi
done
"$cli" info
