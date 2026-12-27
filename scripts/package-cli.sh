#!/usr/bin/env bash
# Package the actual target binaries, then exercise the unpacked CLI on native runners.
set -euo pipefail

target="${1:?expected a Rust target}"
tag="v$(python3 -I scripts/release.py version)"
out=target/delivery
mkdir -p "$out"
export COPYFILE_DISABLE=1 CARGO_PROFILE_RELEASE_STRIP=symbols
export RUSTFLAGS="--remap-path-prefix=$HOME=build --remap-path-prefix=$PWD=source"
cargo build --locked --release -p pobr -p pobr-pack --target "$target"
archive="$out/pobr-$tag-$target.tar.gz"
bin="target/$target/release"
python3 -I .githooks/scan-hygiene.py files "$bin/pobr" "$bin/pobr-pack"
tar -czf "$archive" LICENSE -C "$bin" pobr pobr-pack

if [[ $(rustc -vV | sed -n 's/^host: \([^-]*\)-.*/\1/p') == "${target%%-*}" ]]; then
  verify=$(mktemp -d)
  trap 'rm -rf "$verify"' EXIT
  tar -xzf "$archive" -C "$verify"
  tar -xzf "$out/pobr-data-$tag.tar.gz" -C "$verify" game-pack.json
  test "$("$verify/pobr" --version)" = "pobr ${tag#v}"
  "$verify/pobr" --skill >/dev/null
  "$verify/pobr" doctor --pack "$verify/game-pack.json" --json | jq -e '.status == "ok" and .pack != null'
fi
