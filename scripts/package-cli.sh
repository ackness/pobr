#!/usr/bin/env bash
# Package the actual target binaries, then exercise the unpacked CLI on native runners.
set -euo pipefail

target="${1:?expected a Rust target}"
tag="v$(python3 -I scripts/release.py version)"
out=target/delivery
mkdir -p "$out"
export CARGO_PROFILE_RELEASE_STRIP=symbols
export RUSTFLAGS="--remap-path-prefix=$HOME=build --remap-path-prefix=$PWD=source"
cargo build --locked --release -p pobr --target "$target"
archive="$out/pobr-$tag-$target.tar.gz"
bin="target/$target/release"
python3 -I .githooks/scan-hygiene.py files "$bin/pobr"
tar -czf "$archive" LICENSE -C "$bin" pobr

verify=$(mktemp -d)
trap 'rm -rf "$verify"' EXIT
tar -xzf "$archive" -C "$verify"
if [[ -f "$out/pobr-data-$tag.tar.gz" ]]; then
  tar -xzf "$out/pobr-data-$tag.tar.gz" -C "$verify" game-pack.json
elif [[ -f web/public/data/game-pack.json ]]; then
  cp web/public/data/game-pack.json "$verify/game-pack.json"
else
  echo "Missing verified game-pack.json (expected $out/pobr-data-$tag.tar.gz or web/public/data/game-pack.json)" >&2
  exit 1
fi
test "$("$verify/pobr" --version)" = "pobr ${tag#v}"
"$verify/pobr" --skill >/dev/null
"$verify/pobr" doctor --pack "$verify/game-pack.json" --json | jq -e '.status == "ok" and .pack != null'
