#!/bin/sh
# Cybercenter one-command installer for Linux (x86_64 / aarch64) and macOS (Apple Silicon).
# Usage: curl -fsSL https://raw.githubusercontent.com/masterhej/cybercenter/main/install.sh | sh
set -eu

REPO="masterhej/cybercenter"
VERSION="${CYBERCENTER_VERSION:-latest}"

if [ "$VERSION" = "latest" ]; then
  BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
  BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
fi

OS=$(uname -s)
ARCH=$(uname -m)

case "$OS" in
  Linux)
    case "$ARCH" in
      x86_64|amd64) ASSET="cybercenter-x86_64-unknown-linux-musl" ;;
      aarch64|arm64) ASSET="cybercenter-aarch64-unknown-linux-musl" ;;
      *) echo "cybercenter install: unsupported Linux architecture: $ARCH" >&2; exit 1 ;;
    esac
    ;;
  Darwin)
    case "$ARCH" in
      arm64|aarch64) ASSET="cybercenter-aarch64-apple-darwin" ;;
      x86_64)
        echo "cybercenter install: no prebuilt Intel macOS binary yet; build from source with:" >&2
        echo "  git clone https://github.com/${REPO}.git && cd cybercenter && cargo build --release" >&2
        exit 1
        ;;
      *) echo "cybercenter install: unsupported macOS architecture: $ARCH" >&2; exit 1 ;;
    esac
    ;;
  *)
    echo "cybercenter install: unsupported OS: $OS (supports Linux and macOS)" >&2
    exit 1
    ;;
esac

if [ -n "${CYBERCENTER_INSTALL_DIR:-}" ]; then
  INSTALL_DIR="$CYBERCENTER_INSTALL_DIR"
elif [ "$(id -u)" -eq 0 ]; then
  INSTALL_DIR="/usr/local/bin"
elif [ -w "/usr/local/bin" ]; then
  INSTALL_DIR="/usr/local/bin"
else
  INSTALL_DIR="${HOME}/.local/bin"
fi

TMP=$(mktemp -d "${TMPDIR:-/tmp}/cybercenter-install.XXXXXX")
trap 'rm -rf "$TMP"' EXIT

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$2" "$1"
  else
    echo "cybercenter install: curl or wget is required" >&2
    exit 1
  fi
}

echo "Downloading ${ASSET} from ${REPO} (${VERSION})..."
download "${BASE_URL}/${ASSET}" "${TMP}/${ASSET}"
download "${BASE_URL}/SHA256SUMS" "${TMP}/SHA256SUMS"

EXPECTED=$(awk -v f="$ASSET" '$2 == f { print $1 }' "${TMP}/SHA256SUMS")
if [ -z "$EXPECTED" ]; then
  echo "cybercenter install: ${ASSET} not found in SHA256SUMS" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  ACTUAL=$(sha256sum "${TMP}/${ASSET}" | awk '{ print $1 }')
elif command -v shasum >/dev/null 2>&1; then
  ACTUAL=$(shasum -a 256 "${TMP}/${ASSET}" | awk '{ print $1 }')
else
  echo "cybercenter install: sha256sum or shasum is required to verify download" >&2
  exit 1
fi

if [ "$ACTUAL" != "$EXPECTED" ]; then
  echo "cybercenter install: SHA-256 mismatch!" >&2
  echo "  expected: $EXPECTED" >&2
  echo "  actual:   $ACTUAL" >&2
  exit 1
fi

mkdir -p "$INSTALL_DIR"
chmod +x "${TMP}/${ASSET}"
if [ "$OS" = "Darwin" ] && command -v xattr >/dev/null 2>&1; then
  xattr -d com.apple.quarantine "${TMP}/${ASSET}" 2>/dev/null || true
fi

TARGET="${INSTALL_DIR}/cybercenter"
mv -f "${TMP}/${ASSET}" "$TARGET"

echo "Installed cybercenter to ${TARGET} (SHA-256 verified)."
case ":${PATH}:" in
  *":${INSTALL_DIR}:"*)
    echo "Run 'cybercenter' to start (or 'cybercenter --demo' for offline showcase)."
    ;;
  *)
    echo "Add ${INSTALL_DIR} to your PATH to run 'cybercenter' directly:"
    echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    ;;
esac
