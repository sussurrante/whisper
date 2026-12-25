#!/usr/bin/env bash
# The crates.io side of .github/workflows/release-crates.yml (#69).
#
#   publish-crates.sh verify    package and build every crate as crates.io would get it; uploads nothing
#   publish-crates.sh publish   upload the versions crates.io does not have yet, in dependency order;
#                               needs CARGO_REGISTRY_TOKEN
#
# `publish` does not build (--no-verify): no build script runs while the token is in the environment.
# `verify` is the build, so run it first, on the same commit.
set -euo pipefail
cd "$(dirname "$0")/../.."

mode=${1:-}
case "$mode" in
  verify | publish) ;;
  *) echo "usage: publish-crates.sh verify|publish" >&2; exit 2 ;;
esac

# name:directory, in dependency order. laravel-rust is its own workspace.
crates=(
  sussurrante-whisper-sys:core/whisper-sys
  sussurrante-whisper-core:core/whisper-core
  sussurrante-whisper:rust
  sussurrante-whisper-laravel-rust:laravel-rust
)

version_of() { # directory
  cargo metadata --no-deps --format-version 1 --manifest-path "$1/Cargo.toml" |
    python3 -I -c 'import json,os,sys; d=os.path.abspath(sys.argv[1]); print(next(p["version"] for p in json.load(sys.stdin)["packages"] if os.path.dirname(p["manifest_path"])==d))' "$1"
}

published() { # name version
  local index
  # 404 is a name crates.io has never seen; any other failure stops the script.
  index=$(curl -sS -w '\n%{http_code}' "https://index.crates.io/${1:0:2}/${1:2:2}/$1")
  case "${index##*$'\n'}" in
    200) grep -qF "\"vers\":\"$2\"" <<<"$index" ;;
    404) return 1 ;;
    *) echo "publish-crates.sh: the crates.io index answered ${index##*$'\n'} for $1" >&2; exit 1 ;;
  esac
}

if [ "$mode" = verify ]; then
  # Together, so that a new version of one is checked against the new version of the one it needs.
  cargo publish --dry-run --locked -p sussurrante-whisper-sys -p sussurrante-whisper-core -p sussurrante-whisper
  # The provider takes the language package from the registry, so a version that is not there yet
  # cannot be checked from here; its own CI builds it against ../rust.
  language=$(version_of rust)
  if published sussurrante-whisper "$language"; then
    cargo publish --dry-run --locked --manifest-path laravel-rust/Cargo.toml
  else
    echo "::notice::sussurrante-whisper $language is not on crates.io yet: the Laravel Rust provider is not verified"
  fi
  exit 0
fi

: "${CARGO_REGISTRY_TOKEN:?publish needs a crates.io token}"
for entry in "${crates[@]}"; do
  name=${entry%%:*} dir=${entry#*:}
  version=$(version_of "$dir")
  if published "$name" "$version"; then
    echo "$name $version is already on crates.io: skipped"
    continue
  fi
  cargo publish --locked --no-verify --manifest-path "$dir/Cargo.toml" -p "$name"
done
