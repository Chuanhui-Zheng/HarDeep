#!/bin/sh
# HarDeep installer — installs the pure-Rust native binary.
# Usage: curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh
# Optional: HARDEEP_VERSION=v0.9.0 HARDEEP_INSTALL_DIR="$HOME/.local/bin" sh install.sh
set -eu

VERSION="${HARDEEP_VERSION:-0.9.0}"
REPO="Chuanhui-Zheng/HarDeep"
DEST="${HARDEEP_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*"; }
fail() { printf 'hardeep installer: %s\n' "$*" >&2; exit 1; }

