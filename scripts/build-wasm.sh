#!/usr/bin/env bash
# Build the stripped wasm32-wasip1 solver module for fasterhenry.org/workbench/
# and place it under site/assets/wasm/fasterhenry_wasm.wasm so site/build.py
# remains stdlib-only.
#
# Usage:
#   scripts/build-wasm.sh

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
OUT_DIR="${REPO_ROOT}/site/assets/wasm"
OUT_WASM="${OUT_DIR}/fasterhenry_wasm.wasm"

cd "${REPO_ROOT}"

if ! rustup target list --installed | grep -qx 'wasm32-wasip1'; then
  echo "[build-wasm] installing rustup target wasm32-wasip1" >&2
  rustup target add wasm32-wasip1
fi

echo "[build-wasm] compiling fasterhenry-wasm (release, wasm32-wasip1, symbols stripped)" >&2
RUSTFLAGS="-C strip=symbols" cargo build --release --target wasm32-wasip1 -p fasterhenry-wasm

mkdir -p "${OUT_DIR}"
TARGET_DIR="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
cp "${TARGET_DIR}/wasm32-wasip1/release/fasterhenry-wasm.wasm" "${OUT_WASM}"
ls -lh "${OUT_WASM}" >&2
