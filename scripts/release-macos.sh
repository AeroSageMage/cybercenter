#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

if [ "$(uname -s)" != "Darwin" ]; then
  echo "release-macos: must run on macOS (Darwin), found $(uname -s)" >&2
  exit 1
fi

command -v cargo >/dev/null 2>&1 || { echo "release-macos: cargo is required" >&2; exit 1; }
command -v python3 >/dev/null 2>&1 || { echo "release-macos: python3 is required" >&2; exit 1; }
command -v shasum >/dev/null 2>&1 || { echo "release-macos: shasum is required" >&2; exit 1; }
command -v file >/dev/null 2>&1 || { echo "release-macos: file is required" >&2; exit 1; }

cargo test --all-targets
cargo build --locked --release

binary=target/release/cybercenter
test -x "$binary"
size=$(wc -c < "$binary" | tr -d '[:space:]')
if [ "$size" -ge 26214400 ]; then
  echo "release-macos: binary is $size bytes (limit: less than 26214400)" >&2
  exit 1
fi

python3 scripts/pty_check.py "$binary"

arch=$(uname -m)
case "$arch" in
  arm64|aarch64) arch=aarch64; mach_arch=arm64 ;;
  x86_64) mach_arch=x86_64 ;;
  *)
    echo "release-macos: unsupported architecture $arch" >&2
    exit 1
    ;;
esac

if ! file "$binary" | grep -Eq "Mach-O 64-bit executable ${mach_arch}($|[[:space:]])"; then
  echo "release-macos: unexpected binary format: $(file "$binary")" >&2
  exit 1
fi

name="cybercenter-${arch}-apple-darwin"
rm -rf dist
mkdir -p dist
cp "$binary" "dist/$name"
cp LICENSE NOTICE README.md config.example.toml dist/
(
  cd dist
  shasum -a 256 "$name" LICENSE NOTICE README.md config.example.toml > SHA256SUMS
)
