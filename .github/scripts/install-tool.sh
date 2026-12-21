#!/usr/bin/env bash
# Download a release tarball of a tool, check its SHA-256 and unpack it (#40: every downloaded
# tool is pinned by version and checksum, like rustup-init in ensure-rust.sh).
# Usage: install-tool.sh <url> <sha256> <dest-dir>   (the tarball's top directory is stripped)
set -euo pipefail
url=${1:?url}; sum=${2:?sha256}; dest=${3:?dest}
mkdir -p "$dest"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl --proto '=https' --tlsv1.2 -sSfL -o "$tmp/tool.tar.gz" "$url"
echo "$sum  $tmp/tool.tar.gz" | sha256sum -c -
tar -xzf "$tmp/tool.tar.gz" -C "$dest" --strip-components=1
