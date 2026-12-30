#!/usr/bin/env bash
set -euo pipefail

force=${POBR_FORCE_WASM_BUILD:-0}
fetch=0
args=()
for arg in "$@"; do
  if [[ $arg == --force ]]; then
    force=1
  elif [[ $arg == --fetch ]]; then
    fetch=1
  else
    args+=("$arg")
  fi
done
target="${args[0]:-web}"
out="${args[1]:-$PWD/web/public/wasm}"
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$HOME=build --remap-path-prefix=$PWD=source"

files=(pobr_wasm{.js,.d.ts,_bg.wasm,_bg.wasm.d.ts})
stamp=${POBR_WASM_STAMP:-target/wasm.sha256}
fingerprint() {
  python3 -IS scripts/wasm-fingerprint.py "$target" "$1" "${files[@]}"
}

before=$(fingerprint "$out")
if [[ $force != 1 && -f $stamp && $before == *:* && $before == "$(<"$stamp")" ]]; then
  echo "Verified cached WASM package ($target)"
  exit 0
fi

if [[ $fetch == 1 ]]; then
  cargo fetch --locked
fi

mkdir -p target
stage=$(mktemp -d "$PWD/target/wasm-pkg.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
wasm-pack build apps/wasm --target "$target" --release --out-dir "$stage" -- --locked --offline
after=$(fingerprint "$stage")
if [[ $before == uncacheable || $after == uncacheable ]]; then
  for file in "${files[@]}"; do
    if [[ ! -f $stage/$file || ! -s $stage/$file ]]; then
      echo "WASM package is incomplete: missing $file" >&2
      exit 1
    fi
  done
elif [[ $after != "${before%%:*}:"* ]]; then
  echo "WASM inputs changed during build or package is incomplete" >&2
  exit 1
fi

mkdir -p "$out"
for file in "${files[@]}"; do
  if [[ -d "$out/$file" ]]; then
    echo "Expected a file at $out/$file" >&2
    exit 1
  fi
  mv -f "$stage/$file" "$out/$file"
done
if [[ $before != uncacheable && $after == *:* ]]; then
  mkdir -p "$(dirname "$stamp")"
  printf '%s\n' "$after" > "$stage/stamp"
  mv -f "$stage/stamp" "$stamp"
else
  rm -f "$stamp"
fi
