#!/usr/bin/env bash
# The one step that creates a GitHub Release (#40), run only by the `publish` job of release.yml
# for a pushed `core-v*` tag. With DRY_RUN=1 (the dry run's `rehearsal` job, which has no write
# permission at all) it checks everything the real run would and prints the command it would run;
# it never creates anything.
# Usage: publish-release.sh <tag> <version> <dist-dir>
# dist-dir holds: the six archives, SHA256SUMS, core-pin.json, sealed-goldens-<version>.tar.gz
set -euo pipefail
tag=${1:?tag}; version=${2:?version}; dist=${3:?dist dir}
targets="linux-x86_64-v3 linux-arm64-v8.2 macos-arm64"
files=()
for t in $targets; do
  for a in "sussurrante-whisper-core-$version-$t.tar.gz" "sussurrante-whisper-core-$version-$t-static.tar.gz"; do
    [ -f "$dist/$a" ] || { echo "missing $a"; exit 1; }
    grep -q "  $a\$" "$dist/SHA256SUMS" || { echo "$a is not in SHA256SUMS"; exit 1; }
    grep -q "\"asset\": \"$a\"" "$dist/core-pin.json" || { echo "$a is not in core-pin.json"; exit 1; }
    files+=("$dist/$a")
  done
done
files+=("$dist/SHA256SUMS" "$dist/core-pin.json" "$dist/sealed-goldens-$version.tar.gz")
for f in "${files[@]}"; do [ -f "$f" ] || { echo "missing $f"; exit 1; }; done
(cd "$dist" && shasum -a 256 -c SHA256SUMS)

notes=$(mktemp)
cat > "$notes" <<NOTES
Native core $version.

Per target (\`linux-x86_64-v3\`, \`linux-arm64-v8.2\`, \`macos-arm64\`): the shared archive (cdylib, CLI, licence, notices) and the static archive (the object Rust links). SHA-256 checksums are in \`SHA256SUMS\`, each archive has a build-provenance attestation:

    gh attestation verify <archive> --repo $GITHUB_REPOSITORY --source-ref refs/tags/$tag

\`core-pin.json\` is what the packages pin. \`sealed-goldens-$version.tar.gz\` holds the sealed goldens manifests: commit them with \`cargo xtask release apply-seal\`.
NOTES

if [ "${DRY_RUN:-}" = 1 ]; then
  if gh release view "$tag" >/dev/null 2>&1; then echo "a release $tag exists"; exit 1; fi
  echo "DRY RUN: no release $tag exists, and none was created. The real run would execute:"
  echo "  gh release create $tag --verify-tag --title 'Native core $version' --notes-file <notes> \\"
  printf '    %s\n' "${files[@]}"
  echo "--- release notes ---"; cat "$notes"
  exit 0
fi
gh release create "$tag" --verify-tag --title "Native core $version" --notes-file "$notes" "${files[@]}"
