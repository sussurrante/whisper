#!/usr/bin/env bash
# The Rust section of THIRD_PARTY_NOTICES (#40), on stdout. The sys and core crates are published
# to crates.io, so cargo-about's `private` would list them as third-party code under their combined
# licence. They are marked private again in a throwaway copy of the tracked files.
set -euo pipefail
cd "$(dirname "$0")/../.."
copy=$(mktemp -d)
trap 'rm -rf "$copy"' EXIT
git ls-files -z | tar --null -T - -cf - | tar -xf - -C "$copy"
for crate in whisper-sys whisper-core; do
  sed -i 's/^\[package\]$/[package]\npublish = false/' "$copy/core/$crate/Cargo.toml"
done
cargo-about generate --config "$copy/about.toml" --manifest-path "$copy/core/whisper-cdylib/Cargo.toml" "$copy/core/notices/about.hbs"
