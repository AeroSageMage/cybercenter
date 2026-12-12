#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

command -v cargo-zigbuild >/dev/null 2>&1 || { echo "release: cargo-zigbuild is required" >&2; exit 1; }
command -v zig >/dev/null 2>&1 || { echo "release: zig is required" >&2; exit 1; }
command -v readelf >/dev/null 2>&1 || { echo "release: readelf is required to check static linking" >&2; exit 1; }
command -v sha256sum >/dev/null 2>&1 || { echo "release: sha256sum is required" >&2; exit 1; }

rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
rm -rf dist
mkdir -p dist/docs
for target in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  cargo zigbuild --locked --release --target "$target"
  binary="target/$target/release/cybercenter"
  test -x "$binary"
  size=$(wc -c < "$binary" | tr -d ' ')
  if [ "$size" -ge 26214400 ]; then
    echo "release: $target binary is $size bytes (limit: less than 26214400)" >&2
    exit 1
  fi
  if readelf -l "$binary" | grep -q 'INTERP'; then
    echo "release: $target binary has a dynamic interpreter; expected static musl" >&2
    exit 1
  fi
  if readelf -d "$binary" 2>/dev/null | grep -q 'NEEDED'; then
    echo "release: $target binary has dynamic dependencies; expected static musl" >&2
    exit 1
  fi
  cp "$binary" "dist/cybercenter-$target"
done

cp README.md LICENSE NOTICE config.example.toml dist/
cp -R docs/. dist/docs/
(
  cd dist
  # shellcheck disable=SC2046
  sha256sum cybercenter-* LICENSE NOTICE README.md config.example.toml $(find docs -type f | sort) > SHA256SUMS
)
