#!/usr/bin/env bash
# Build the headless runtime in a fresh directory, outside the application checkout.
set -euo pipefail

root=${1:?expected a new directory}
mkdir "$root"
git clone -q --depth=1 --branch "${POB2_TAG:?}" \
  https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git "$root/pob2"
test "$(git -C "$root/pob2" rev-parse HEAD)" = "${POB2_SHA:?}"

checkout_source() {
  local name=$1 repository=$2 revision=$3
  mkdir "$root/$name"
  git -C "$root/$name" init -q
  git -C "$root/$name" fetch -q --no-tags --depth=1 "https://github.com/$repository.git" "$revision"
  git -C "$root/$name" checkout --quiet --detach "$revision"
}

# Match the upstream headless runtime. Never run the release's installer or Dockerfile.
checkout_source luajit LuaJIT/LuaJIT 2460b3ff93a1c955de3d62cfc825de7d68dc272e
checkout_source utf8 starwing/luautf8 1bb70d45208d4033dcc75efee968be70534dd3ab
make -C "$root/luajit" -j2
cc -O2 -fPIC -shared -I"$root/luajit/src" "$root/utf8/lutf8lib.c" -o "$root/lua-utf8.so"
