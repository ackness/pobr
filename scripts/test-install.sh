#!/bin/sh
# Offline execution tests for install.sh under both sh and bash.
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
installer="$repo_root/install.sh"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target=x86_64-unknown-linux-musl ;;
  Linux-aarch64|Linux-arm64) target=aarch64-unknown-linux-musl ;;
  Darwin-x86_64) target=x86_64-apple-darwin ;;
  Darwin-arm64) target=aarch64-apple-darwin ;;
  *) printf 'Unsupported test platform: %s-%s\n' "$(uname -s)" "$(uname -m)" >&2; exit 1 ;;
esac

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

tag=$(awk -F= '/^  tag=/{print $2; exit}' "$installer")
[ -n "$tag" ] || { printf 'Could not read tag from %s\n' "$installer" >&2; exit 1; }
ver=${tag#v}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' 0

stage="$tmp/stage"
dist="$tmp/dist"
shim="$tmp/shim"
mkdir -p "$stage" "$dist" "$shim"

cat > "$stage/pobr" <<EOF
#!/bin/sh
case "\${1:-}" in
  --version) printf 'pobr %s\n' '$ver' ;;
  doctor) [ "\${2:-}" = "--pack" ] && [ -f "\${3:-}" ] ;;
  *) exit 0 ;;
esac
EOF
chmod 755 "$stage/pobr"
printf 'MIT\n' > "$stage/LICENSE"
for f in game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json; do
  printf '{"fixture":"%s"}\n' "$f" > "$stage/$f"
done

cli="pobr-$tag-$target.tar.gz"
data="pobr-data-$tag.tar.gz"
tar -czf "$dist/$cli" -C "$stage" pobr LICENSE
tar -czf "$dist/$data" -C "$stage" game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json

printf '%s  %s\n%s  %s\n' \
  "$(sha256_file "$dist/$cli")" "$cli" \
  "$(sha256_file "$dist/$data")" "$data" > "$dist/SHA256SUMS"
manifest=$(sha256_file "$dist/SHA256SUMS")

sed "s/^  manifest=.*/  manifest=$manifest/" "$installer" > "$tmp/install.sh"
cp "$dist/$data" "$tmp/$data.orig"

cat > "$shim/curl" <<'EOF'
#!/bin/sh
set -eu
out=""
url=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    --proto|--proto-redir|--max-time|--max-filesize) shift 2 ;;
    -*) shift ;;
    *) url=$1; shift ;;
  esac
done
[ -n "$out" ] && [ -n "$url" ] || exit 2
file=${url##*/}
cp "$POBR_TEST_DIST/$file" "$out"
EOF
chmod 755 "$shim/curl"

run_installer() {
  shell_name=$1
  home_dir=$2
  script_path=$3
  HOME="$home_dir" POBR_TEST_DIST="$dist" PATH="$shim:$PATH" "$shell_name" -s < "$script_path"
}

for shell in sh bash; do
  # 1. Happy install
  home="$tmp/home-$shell"
  mkdir -p "$home"
  run_installer "$shell" "$home" "$tmp/install.sh" >/dev/null
  dest="$home/.pobr/$tag-$target"
  [ -x "$home/.pobr/bin/pobr" ]
  [ ! -L "$home/.pobr/bin/pobr" ]
  grep -Fxq '# Managed by the PoBR installer' "$home/.pobr/bin/pobr"
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr $ver" ]
  [ -f "$dest/game-pack.json" ]

  # 2. Idempotent reinstall
  run_installer "$shell" "$home" "$tmp/install.sh" >/dev/null
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr $ver" ]

  # 3. Bad checksum rejected cleanly
  bad_home="$tmp/bad-$shell"
  mkdir -p "$bad_home"
  printf 'corrupt' > "$dist/$data"
  status=0
  run_installer "$shell" "$bad_home" "$tmp/install.sh" >/dev/null 2>&1 || status=$?
  cp "$tmp/$data.orig" "$dist/$data"
  [ "$status" -eq 1 ]
  [ ! -e "$bad_home/.pobr/bin/pobr" ]

  # 4a. Non-managed regular file at ~/.pobr/bin/pobr is refused and untouched
  foreign="$tmp/foreign-$shell"
  mkdir -p "$foreign/.pobr/bin"
  printf '#!/bin/sh\necho custom\n' > "$foreign/.pobr/bin/pobr"
  status=0
  run_installer "$shell" "$foreign" "$tmp/install.sh" >/dev/null 2>&1 || status=$?
  [ "$status" -eq 1 ]
  grep -Fxq 'echo custom' "$foreign/.pobr/bin/pobr"

  # 4b. Symlinked ~/.pobr/bin/pobr is refused and untouched
  sym="$tmp/sym-$shell"
  mkdir -p "$sym/.pobr/bin"
  ln -s /bin/true "$sym/.pobr/bin/pobr"
  status=0
  run_installer "$shell" "$sym" "$tmp/install.sh" >/dev/null 2>&1 || status=$?
  [ "$status" -eq 1 ]
  [ -L "$sym/.pobr/bin/pobr" ]

  # 5. Modified $dest is refused and untouched
  printf 'tampered\n' >> "$dest/game-pack.json"
  status=0
  run_installer "$shell" "$home" "$tmp/install.sh" >/dev/null 2>&1 || status=$?
  [ "$status" -eq 1 ]
  grep -Fq 'tampered' "$dest/game-pack.json"
done

printf 'install.sh offline checks passed (sh, bash)\n'
