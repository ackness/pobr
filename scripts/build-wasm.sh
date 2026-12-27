#!/usr/bin/env bash
set -euo pipefail

target="${1:-web}"
out="${2:-$PWD/web/public/wasm}"
stage="$PWD/target/wasm-pkg-$target"
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=build --remap-path-prefix=$PWD=source"
wasm-pack build apps/wasm --target "$target" --release --out-dir "$stage" -- --locked --offline
mkdir -p "$out"
cp "$stage"/pobr_wasm{.js,.d.ts,_bg.wasm,_bg.wasm.d.ts} "$out/"
