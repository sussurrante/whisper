#!/usr/bin/env bash
# cargo-deny and cargo-about for the licence checks and the notices (#40), one place for both
# workflows. Versions and checksums are pinned; the tools land in $RUNNER_TEMP/tools, which is
# put on the PATH of the later steps.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dest=${RUNNER_TEMP:?}/tools
"$here/install-tool.sh" https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c "$dest"
"$here/install-tool.sh" https://github.com/EmbarkStudios/cargo-about/releases/download/0.9.3/cargo-about-0.9.3-x86_64-unknown-linux-musl.tar.gz 3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4 "$dest"
echo "$dest" >> "${GITHUB_PATH:?}"
