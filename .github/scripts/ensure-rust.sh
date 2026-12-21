#!/usr/bin/env bash
# Sourced by the container scripts: rustup-init at a fixed version, checked against its published
# SHA-256 (not the moving sh.rustup.rs script), unless cargo is already there.
set -euxo pipefail
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
if ! command -v cargo >/dev/null 2>&1; then
  # rustup-init at a fixed version, checked against its published SHA-256 (not the moving
  # sh.rustup.rs script).
  case "$(uname -m)" in
    x86_64) sum=20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c ;;
    aarch64) sum=e3853c5a252fca15252d07cb23a1bdd9377a8c6f3efa01531109281ae47f841c ;;
  esac
  curl --proto '=https' --tlsv1.2 -sSfo /tmp/rustup-init \
    "https://static.rust-lang.org/rustup/archive/1.28.2/$(uname -m)-unknown-linux-gnu/rustup-init"
  echo "$sum  /tmp/rustup-init" | sha256sum -c -
  chmod +x /tmp/rustup-init
  /tmp/rustup-init -y --profile minimal
fi
. "$HOME/.cargo/env"
