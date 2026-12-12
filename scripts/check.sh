#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

lizard_bin=${LIZARD:-lizard}
if ! command -v "$lizard_bin" >/dev/null 2>&1 && [ -x .venv/bin/lizard ]; then
  lizard_bin=.venv/bin/lizard
fi
if ! command -v "$lizard_bin" >/dev/null 2>&1; then
  echo "check: install lizard==1.17.31 (python3 -m pip install lizard==1.17.31)" >&2
  exit 1
fi
lizard_version=$("$lizard_bin" --version)
if [ "$lizard_version" != "1.17.31" ]; then
  echo "check: expected Lizard 1.17.31, found $lizard_version" >&2
  exit 1
fi

cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
"$lizard_bin" -l rust -C 10 -i 0 -w src tests
