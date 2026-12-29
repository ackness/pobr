#!/usr/bin/env bash
# The same gate runs in source checkouts and on release tags.
set -euo pipefail

for shell in sh bash; do
  "$shell" -n install.sh
  "$shell" -n scripts/test-install.sh
  "$shell" -s -- --help < install.sh > /dev/null
  for option in --uninstall --clean --upgrade --unknown; do
    status=0
    # No tools or home directory should be needed to reject arguments.
    env -i PATH=/dev/null "$(command -v "$shell")" -s -- "$option" < install.sh 2>/dev/null || status=$?
    test "$status" = 2
  done
done
sh scripts/test-install.sh
bash -n scripts/pages.sh
cargo fmt --all --check
cargo fetch --locked
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo build --locked -p pobr-wasm --target wasm32-unknown-unknown
RUSTFLAGS="--remap-path-prefix=$HOME=build --remap-path-prefix=$PWD=source" \
  CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --locked --release -p pobr
python3 -I scripts/test-hygiene.py
python3 -I scripts/test-data.py
python3 -I scripts/prepare-data.py "$@"

export POBR_NEXT_PACK="$PWD/web/public/data/game-pack.json"
export POBR_NEXT_LOCALE_EN="$PWD/web/public/data/locale-en.json"
export POBR_NEXT_LOCALE_CN="$PWD/web/public/data/locale-zh-CN.json"
export POBR_NEXT_LOCALE_TW="$PWD/web/public/data/locale-zh-TW.json"
cargo test --locked --workspace
target/release/pobr serve --stdio < docs/session.ndjson |
  jq -e -s 'length == 4 and all(.[]; .ok == true)
    and .[0].result.session_id == 1
    and .[1].result.complete == true
    and .[1].result.deltas[0].metric == "max_mana"
    and .[1].result.deltas[0].delta == 20
    and .[2].result.complete == true
    and .[2].result.metrics.max_mana == 300
    and .[3].result.closed == true'

scripts/build-wasm.sh
pnpm --dir web install --frozen-lockfile
bun test packages/sdk/src/index.test.ts apps/worker/src/index.test.ts
(
  cd web
  pnpm exec tsc --ignoreConfig --strict --noEmit --target ES2022 --module NodeNext --allowImportingTsExtensions \
    ../packages/sdk/src/index.ts ../apps/worker/src/index.ts
  bun test
  pnpm run build
)
python3 -I .githooks/scan-hygiene.py files target/release/pobr web/public/data web/dist
tag="v$(python3 -I scripts/release.py version)"
out="$PWD/target/delivery"
mkdir -p "$out"
tar -czf "$out/pobr-data-$tag.tar.gz" LICENSE -C web/public/data game-pack.json locale-{en,zh-CN,zh-TW}.json
tar -czf "$out/pobr-wasm-$tag-web.tar.gz" LICENSE -C web/public/wasm pobr_wasm{.js,.d.ts,_bg.wasm,_bg.wasm.d.ts}
tar -czf "$out/pobr-web-$tag.tar.gz" -C web/dist .
