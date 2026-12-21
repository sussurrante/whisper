#!/usr/bin/env bash
# Shows cargo-deny going red (#40): a throwaway workspace with a dependency that declares no
# licence must fail `check licenses` under the repo's deny.toml, and a licensed one must pass.
# Usage: deny-red.sh <cargo-deny> <repo deny.toml>
set -euo pipefail
deny=$(readlink -f "${1:?cargo-deny}")
cfg=$(readlink -f "${2:?deny.toml}")
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
mkdir -p "$d/app/src" "$d/dep/src"
printf '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\nlicense = "MIT"\n[dependencies]\ndep = { path = "../dep" }\n' > "$d/app/Cargo.toml"
echo 'fn main() {}' > "$d/app/src/main.rs"
echo '' > "$d/dep/src/lib.rs"
printf '[package]\nname = "dep"\nversion = "0.1.0"\nedition = "2021"\n' > "$d/dep/Cargo.toml"
cd "$d/app"
if "$deny" --manifest-path Cargo.toml --config "$cfg" check licenses; then
  echo "cargo-deny accepted a dependency with no licence"; exit 1
fi
echo "red: a dependency with no licence is refused"
printf '[package]\nname = "dep"\nversion = "0.1.0"\nedition = "2021"\nlicense = "MIT"\n' > "$d/dep/Cargo.toml"
"$deny" --manifest-path Cargo.toml --config "$cfg" check licenses
echo "green: the same dependency with a licence passes"
