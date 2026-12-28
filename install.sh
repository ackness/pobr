#!/bin/sh
# Install the published PoBR CLI and its matching data without modifying shell profiles.
set -eu

if [ "$#" -gt 0 ]; then
  case "$1" in
    -h|--help) echo 'Run without arguments to install the PoBR CLI and data for Linux or macOS.'; exit 0 ;;
    *) echo 'PoBR: this installer takes no arguments. See the CLI guide for removal.' >&2; exit 2 ;;
  esac
fi

fail() { printf 'PoBR: %s\n' "$*" >&2; exit 1; }

download() {
  curl -qfsSL --proto '=https' --proto-redir '=https' --max-time 180 --max-filesize 67108864 \
    "https://github.com/ackness/pobr/releases/download/$tag/$1" -o "$1"
}

install_pobr() (
  umask 077
  tag=v0.2.0-rc.1
  manifest=3107dd0ea4f2700000e35c9e305ec11490b84e24905fb3f0d5f4b53ae9be65b8
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) target=x86_64-unknown-linux-musl ;;
    Linux-aarch64|Linux-arm64) target=aarch64-unknown-linux-musl ;;
    Darwin-x86_64) target=x86_64-apple-darwin ;;
    Darwin-arm64) target=aarch64-apple-darwin ;;
    *) fail "Use Linux or macOS on x86-64 or ARM64." ;;
  esac
  if command -v sha256sum >/dev/null; then
    set -- sha256sum -c -
  else
    command -v shasum >/dev/null || fail "Install sha256sum or shasum first."
    set -- shasum -a 256 -c -
  fi

  case "${HOME:-}" in /*) ;; *) fail 'Set HOME to an absolute path.' ;; esac
  # The v0.1 uninstaller owns ~/.local/bin/pobr and ~/.local/share/pobr/data.
  app="$HOME/.pobr"
  bin="$app/bin"
  dest="$app/$tag-$target"
  marker='# Managed by the PoBR installer'
  if [ -L "$bin/pobr" ] || [ -e "$bin/pobr" ]; then
    [ ! -L "$bin/pobr" ] && [ -f "$bin/pobr" ] && grep -Fxq "$marker" "$bin/pobr" ||
      fail 'Check the existing file at ~/.pobr/bin/pobr before installing.'
  fi

  mkdir -p "$bin"
  tmp=$(mktemp -d "$app/.install.XXXXXXXX")
  launcher=
  trap 'rm -rf "$tmp"; if [ -n "$launcher" ]; then rm -f "$launcher"; fi' 0
  cd "$tmp"
  cli="pobr-$tag-$target.tar.gz"
  data="pobr-data-$tag.tar.gz"
  printf 'Downloading PoBR %s (%s)\n' "$tag" "$target"
  download SHA256SUMS
  printf '%s  SHA256SUMS\n' "$manifest" | "$@"
  for file in "$cli" "$data"; do
    download "$file"
    expected=$(awk -v file="$file" '$2 == file { print $1 }' SHA256SUMS)
    [ "${#expected}" = 64 ] || fail "Missing or duplicate digest for $file"
    printf '%s  %s\n' "$expected" "$file" | "$@"
  done

  mkdir runtime
  tar -xzf "$cli" -C runtime pobr LICENSE
  tar -xzf "$data" -C runtime game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json
  [ "$(runtime/pobr --version)" = "pobr ${tag#v}" ] || fail 'Unexpected CLI version.'
  runtime/pobr doctor --pack runtime/game-pack.json
  if [ -e "$dest" ] || [ -L "$dest" ]; then
    [ -d "$dest" ] && [ ! -L "$dest" ] && [ -x "$dest/pobr" ] || fail "Check the existing installation at $dest"
    for file in runtime/*; do
      old="$dest/${file##*/}"
      [ -f "$old" ] && [ ! -L "$old" ] && cmp -s "$file" "$old" || fail "Modified installation at $dest"
    done
  else
    mv runtime "$dest"
  fi

  launcher=$(mktemp "$bin/.pobr.XXXXXXXX")
  cat > "$launcher" <<EOF
#!/bin/sh
$marker
root="\$HOME/.pobr/$tag-$target"
export POBR_PACK="\${POBR_PACK:-\$root/game-pack.json}"
exec "\$root/pobr" "\$@"
EOF
  chmod 755 "$launcher"
  mv -f "$launcher" "$bin/pobr"
  launcher=
  printf 'Installed %s/pobr\nGame data: %s\n' "$bin" "$dest"
  if [ "$(command -v pobr || true)" != "$bin/pobr" ]; then
    printf '%s\n' 'Use this version in your shell: export PATH="$HOME/.pobr/bin:$PATH"'
  fi
)

# A truncated download must not start an installation.
install_pobr </dev/null
