#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-web}"
OUT_DIR="${2:-../.local/scratch/wasm-pkg-${TARGET}}"

exec mise x aqua:wasm-bindgen/wasm-pack@0.15.1 -- \
  wasm-pack build apps/wasm --target "$TARGET" --release --out-dir "$OUT_DIR" -- --locked --offline
