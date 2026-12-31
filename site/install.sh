#!/bin/sh
# HarDeep installer — installs the pure-Rust native binary.
# Usage: curl -fsSL https://chuanhui-zheng.github.io/HarDeep/install.sh | sh
# Optional: HARDEEP_VERSION=v0.9.2 HARDEEP_INSTALL_DIR="$HOME/.local/bin" sh install.sh
set -eu

VERSION="${HARDEEP_VERSION:-0.9.2}"
REPO="Chuanhui-Zheng/HarDeep"
DEST="${HARDEEP_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*"; }
fail() { printf 'hardeep installer: %s\n' "$*" >&2; exit 1; }

case "$(uname -s 2>/dev/null || echo unknown)" in
  Darwin) OS="apple-darwin" ;;
  Linux) OS="unknown-linux-gnu" ;;
  MINGW*|MSYS*|CYGWIN*) OS="pc-windows-msvc" ;;
  *) OS="" ;;
esac
case "$(uname -m 2>/dev/null || echo unknown)" in
  arm64|aarch64) ARCH="aarch64" ;;
  x86_64|amd64) ARCH="x86_64" ;;
  *) ARCH="" ;;
esac
TRIPLE="${ARCH}-${OS}"
ASSET="hardeep-${VERSION}-${TRIPLE}"
URL="https://github.com/${REPO}/releases/download/v${VERSION}/${ASSET}"

say ""
say "  ◉ HAR⋆DEEP installer · v${VERSION} · pure Rust"
say "  ─────────────────────────────────────────────"
say "  platform  ${TRIPLE:-unsupported}"
say "  target    ${DEST}/hardeep"
say ""

mkdir -p "$DEST"

installed=0
if [ -n "$ARCH" ] && [ -n "$OS" ]; then
  TMP="$(mktemp "${TMPDIR:-/tmp}/hardeep-install.XXXXXX")"
  say "  ▸ downloading native binary from GitHub Releases …"
  if curl -fsSL --max-time 90 -o "$TMP" "$URL" 2>/dev/null; then
    chmod 755 "$TMP"
    mv "$TMP" "$DEST/hardeep"
    ln -sf "$DEST/hardeep" "$DEST/hd" 2>/dev/null || true
    installed=1
  else
    rm -f "$TMP"
    say "  ! prebuilt asset not available for ${TRIPLE}"
  fi
fi

if [ "$installed" -eq 0 ]; then
  if command -v cargo >/dev/null 2>&1; then
    say "  ▸ building from source with Cargo (v${VERSION}) …"
    cargo install --git "https://github.com/${REPO}.git" --tag "v${VERSION}" --locked --root "$(dirname "$DEST")" hardeep || fail "Cargo build failed."
    installed=1
  else
    fail "No prebuilt binary for ${TRIPLE:-this platform} and Cargo is not installed. Install Rust from https://rustup.rs and retry."
  fi
fi

if [ "$installed" -eq 1 ]; then
  say ""
  say "  ✓ HarDeep installed to ${DEST}/hardeep"
  if "$DEST/hardeep" --version >/dev/null 2>&1; then
    say "  ✓ $($DEST/hardeep --version)"
  fi
  case ":$PATH:" in
    *":$DEST:"*) ;;
    *) say "  ! Add ${DEST} to your PATH: export PATH=\"${DEST}:\$PATH\"" ;;
  esac
  say "  Next: cd into a project and run 'hardeep' or 'hardeep doctor'."
  say ""
fi
