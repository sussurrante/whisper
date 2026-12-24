#!/usr/bin/env bash
# The Rust crate as a user of crates.io builds it (#70, ADR 0006): the three crates packed with
# `cargo package`, built from their unpacked packages in an empty directory with no engine source,
# cache or C++ step, linking the static archive the sys crate downloads from the fake mirror.
# The core is this tree's, packed as a never-published release (`cargo xtask release dev-release`).
#
# Needs a built core: `cargo build -p sussurrante-whisper-cdylib -p sussurrante-whisper-cli`
# (after `cargo xtask core fetch`). CARGO_TARGET_DIR is honoured.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
target=${CARGO_TARGET_DIR:-$root/target}
work=$(mktemp -d)
mirror=
trap '[ -z "$mirror" ] || kill "$mirror" 2>/dev/null; rm -rf "$work"' EXIT

# The newest build of the object, the one the cdylib and CLI above linked.
object=$(ls -t "$target"/debug/build/sussurrante-whisper-sys/*/out/libwsp_engine.a | head -1)
cargo xtask release dev-release --lib-dir "$target/debug" --object "$object" --out "$work/release"

cargo build -p sussurrante-whisper-conformance --bin mirror
"$target/debug/mirror" --core-dir "$work/release" >"$work/mirror.log" 2>&1 &
mirror=$!
for _ in $(seq 50); do grep -q '^listening ' "$work/mirror.log" && break; sleep 0.2; done
url=$(sed -n 's/^listening //p' "$work/mirror.log" | head -1)
[ -n "$url" ] || { cat "$work/mirror.log"; exit 1; }

# (`--no-verify`: the crates are not on crates.io; the consumer below is the verification. The
# patches stand in for crates.io while the crates are `publish = false`.)
for c in sys:core/whisper-sys core:core/whisper-core :rust; do
  name=sussurrante-whisper${c%%:*}
  [ -z "${c%%:*}" ] || name=sussurrante-whisper-${c%%:*}
  CARGO_TARGET_DIR="$work/package" cargo package --no-verify --allow-dirty -p "$name" \
    --config "patch.crates-io.sussurrante-whisper-sys.path=\"$root/core/whisper-sys\"" \
    --config "patch.crates-io.sussurrante-whisper-core.path=\"$root/core/whisper-core\""
done
mkdir -p "$work/crates" "$work/consumer/src"
for f in "$work"/package/package/*.crate; do tar -xzf "$f" -C "$work/crates"; done

version() { sed -n 's/^version = "\(.*\)"/\1/p' "$1" | head -1; }
core=$(version Cargo.toml)
sdk=$(version rust/Cargo.toml)
cat >"$work/consumer/Cargo.toml" <<EOF
[package]
name = "consumer"
version = "0.0.0"
edition = "2021"

[dependencies]
sussurrante-whisper = "=$sdk"

[patch.crates-io]
sussurrante-whisper = { path = "../crates/sussurrante-whisper-$sdk" }
sussurrante-whisper-core = { path = "../crates/sussurrante-whisper-core-$core" }
sussurrante-whisper-sys = { path = "../crates/sussurrante-whisper-sys-$core" }

[workspace]
EOF
cat >"$work/consumer/src/main.rs" <<'EOF'
fn main() {
    // A load calls into the engine, so the program links only if the object is there.
    let e = sussurrante_whisper::Whisper::new().load("./no-such-model.bin").err();
    println!("{}", e.expect("no model").category().code());
}
EOF
cp Cargo.lock "$work/consumer/"

export CARGO_TARGET_DIR="$work/build" SUSSURRANTE_WHISPER_CACHE_DIR="$work/no-cache" \
  SUSSURRANTE_WHISPER_MIRROR="$url" SUSSURRANTE_WHISPER_TEST_PIN="$work/release/core-pin.json"
out=$(cargo run --manifest-path "$work/consumer/Cargo.toml")
[ "$out" = model_missing ] || { echo "expected model_missing, got: $out"; exit 1; }

# docs.rs has no network and links nothing: a check passes with no mirror and no pin.
DOCS_RS=1 SUSSURRANTE_WHISPER_MIRROR=http://127.0.0.1:9 SUSSURRANTE_WHISPER_TEST_PIN= \
  CARGO_TARGET_DIR="$work/build-docs" cargo check --manifest-path "$work/consumer/Cargo.toml"

# A wrong hash fails the build and says why.
sed 's/"sha256": "[0-9a-f]\{8\}/"sha256": "00000000/g' "$work/release/core-pin.json" >"$work/bad-pin.json"
if SUSSURRANTE_WHISPER_TEST_PIN="$work/bad-pin.json" CARGO_TARGET_DIR="$work/build-bad" \
  cargo build --manifest-path "$work/consumer/Cargo.toml" >"$work/bad.log" 2>&1; then
  echo "a wrong SHA-256 built"; exit 1
fi
grep -q 'SHA-256' "$work/bad.log" || { cat "$work/bad.log"; exit 1; }
echo "ok: the packaged crate builds from the mirror's archive, and a wrong SHA-256 fails it"
