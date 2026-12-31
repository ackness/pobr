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

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' 0

dist="$tmp/dist"
shim="$tmp/shim"
mkdir -p "$dist" "$shim"

make_release() {
  rel_tag=$1
  include_cli=${2:-yes}
  rel_ver=${rel_tag#v}
  rel_stage="$tmp/stage-$rel_tag"
  rel_dir="$dist/$rel_tag"
  mkdir -p "$rel_stage" "$rel_dir"

  cat > "$rel_stage/pobr" <<EOF
#!/bin/sh
case "\${1:-}" in
  --version) printf 'pobr %s\n' '$rel_ver' ;;
  doctor) [ "\${2:-}" = "--pack" ] && [ -f "\${3:-}" ] ;;
  *) exit 0 ;;
esac
EOF
  chmod 755 "$rel_stage/pobr"
  printf 'MIT\n' > "$rel_stage/LICENSE"
  for f in game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json; do
    printf '{"fixture":"%s","version":"%s"}\n' "$f" "$rel_ver" > "$rel_stage/$f"
  done

  data="pobr-data-$rel_tag.tar.gz"
  tar -czf "$rel_dir/$data" -C "$rel_stage" game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json
  printf '%s  %s\n' "$(sha256_file "$rel_dir/$data")" "$data" > "$rel_dir/SHA256SUMS"

  if [ "$include_cli" = "yes" ]; then
    cli="pobr-$rel_tag-$target.tar.gz"
    tar -czf "$rel_dir/$cli" -C "$rel_stage" pobr LICENSE
    printf '%s  %s\n' "$(sha256_file "$rel_dir/$cli")" "$cli" >> "$rel_dir/SHA256SUMS"
  fi
}

make_release v0.2.0-rc.2 yes
make_release v0.2.0-rc.10 yes
make_release v0.2.0 yes
make_release v0.3.0-dev.1 yes
make_release v0.2.1-rc.1 no

cp "$dist/v0.2.0-rc.10/pobr-data-v0.2.0-rc.10.tar.gz" "$tmp/data-rc10.orig"

# Mock curl serving /releases/latest redirects, /releases JSON, and release assets.
cat > "$shim/curl" <<'EOF'
#!/bin/sh
set -eu
out=""
dump=""
write_code=0
url=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -o) out=$2; shift 2 ;;
    -D) dump=$2; shift 2 ;;
    -w) write_code=1; shift 2 ;;
    -H|--proto|--proto-redir|--max-time|--max-filesize) shift 2 ;;
    -*) shift ;;
    *) url=$1; shift ;;
  esac
done
[ -n "$url" ] || exit 2

emit_code() {
  if [ "$write_code" -eq 1 ]; then
    printf '%s' "$1"
  fi
}

case "$url" in
  https://github.com/ackness/pobr/releases/latest)
    code=${POBR_TEST_LATEST_CODE:-302}
    if [ -n "$dump" ]; then
      if [ "$code" = "302" ] && [ -n "${POBR_TEST_LATEST_TAG:-}" ]; then
        printf 'HTTP/2 302\r\nlocation: https://github.com/ackness/pobr/releases/tag/%s\r\n\r\n' \
          "$POBR_TEST_LATEST_TAG" > "$dump"
      else
        printf 'HTTP/2 %s\r\n\r\n' "$code" > "$dump"
      fi
    fi
    emit_code "$code"
    ;;
  https://api.github.com/repos/ackness/pobr/releases*)
    code=${POBR_TEST_API_CODE:-200}
    if [ "$code" = "200" ]; then
      cp "$POBR_TEST_RELEASES_JSON" "$out"
    else
      printf '{"message":"blocked"}\n' > "$out"
    fi
    emit_code "$code"
    ;;
  https://github.com/ackness/pobr/releases/download/*)
    if [ "${POBR_TEST_FORBID_DOWNLOAD:-0}" = "1" ]; then
      printf 'unexpected asset download: %s\n' "$url" >&2
      exit 9
    fi
    rel=${url#https://github.com/ackness/pobr/releases/download/}
    rel_tag=${rel%%/*}
    file=${rel#*/}
    src="$POBR_TEST_DIST/$rel_tag/$file"
    if [ -f "$src" ]; then
      cp "$src" "$out"
      emit_code 200
    else
      printf 'Not Found\n' > "$out"
      emit_code 404
    fi
    ;;
  *)
    exit 3
    ;;
esac
EOF
chmod 755 "$shim/curl"

# Fixture 1: pre-v0.2.0 stable (v0.1.14), with RC + dev + draft + nested/body decoy strings.
cat > "$tmp/releases-pre-stable.json" <<'EOF'
[
  {
    "tag_name": "v0.3.0-dev.1",
    "draft": false,
    "prerelease": true,
    "author": {"login": "bot", "tag_name": "v9.9.9"},
    "body": "Notes mentioning \"tag_name\": \"v8.8.8\" and escapes \\\" safely."
  },
  {
    "tag_name": "v0.2.0-rc.2",
    "draft": false,
    "prerelease": true,
    "assets": [{"name": "pobr-v0.2.0-rc.2-x86_64-unknown-linux-musl.tar.gz"}]
  },
  {
    "tag_name": "v0.2.0-rc.10",
    "draft": false,
    "prerelease": true
  },
  {
    "tag_name": "v0.2.0-rc.99",
    "draft": true,
    "prerelease": true
  },
  {
    "tag_name": "v0.1.14",
    "draft": false,
    "prerelease": false
  }
]
EOF

# Fixture 2: minified JSON where v0.2.0 stable is newer than v0.2.0-rc.10, plus v0.3.0-dev.1.
printf '%s' '[{"tag_name":"v0.2.0-rc.10","draft":false,"prerelease":true},{"tag_name":"v0.2.0","draft":false,"prerelease":false},{"tag_name":"v0.3.0-dev.1","draft":false,"prerelease":true}]' \
  > "$tmp/releases-with-stable.json"

# Fixture 3: beta release lacking the current platform's binary.
printf '%s\n' '[{"tag_name":"v0.2.1-rc.1","draft":false,"prerelease":true},{"tag_name":"v0.2.0-rc.2","draft":false,"prerelease":true}]' \
  > "$tmp/releases-missing-platform.json"

run_installer() {
  shell_name=$1
  home_dir=$2
  shift 2
  HOME="$home_dir" POBR_TEST_DIST="$dist" PATH="$shim:$PATH" "$shell_name" -s -- "$@" < "$installer"
}

for shell in sh bash; do
  # 1. Fresh install defaults to stable and fails clearly when latest GitHub stable is v0.1.14.
  home_pre="$tmp/pre-stable-$shell"
  mkdir -p "$home_pre"
  status=0
  out=$(POBR_TEST_LATEST_TAG=v0.1.14 run_installer "$shell" "$home_pre" 2>&1) || status=$?
  [ "$status" -eq 1 ]
  printf '%s\n' "$out" | grep -Fq 'No stable v0.2+ release is published yet'
  printf '%s\n' "$out" | grep -Fq -- '--channel beta'
  [ ! -e "$home_pre/.pobr/bin/pobr" ]
  [ ! -e "$home_pre/.pobr/channel" ]

  # 2. --channel beta selects highest SemVer RC (v0.2.0-rc.10) and saves channel "beta".
  home="$tmp/home-$shell"
  mkdir -p "$home"
  POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$home" --channel beta >/dev/null
  dest_rc10="$home/.pobr/v0.2.0-rc.10-$target"
  [ -x "$home/.pobr/bin/pobr" ]
  [ ! -L "$home/.pobr/bin/pobr" ]
  grep -Fxq '# Managed by the PoBR installer' "$home/.pobr/bin/pobr"
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.2.0-rc.10" ]
  [ -f "$dest_rc10/game-pack.json" ]
  [ -f "$dest_rc10/.pobr-checksums" ]
  [ "$(cat "$home/.pobr/channel")" = "beta" ]

  # 3. Re-running with no args remembers saved channel ("beta") and skips download when already up to date.
  out=$(POBR_TEST_FORBID_DOWNLOAD=1 POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$home")
  printf '%s\n' "$out" | grep -Fq 'PoBR v0.2.0-rc.10'
  printf '%s\n' "$out" | grep -Fq 'already up to date'

  # 4. --channel rc aliases beta and skips download when already up to date; --force re-downloads & verifies.
  POBR_TEST_FORBID_DOWNLOAD=1 POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$home" --channel=rc >/dev/null
  out=$(POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$home" --force --channel beta)
  printf '%s\n' "$out" | grep -Fq 'Downloading PoBR v0.2.0-rc.10'
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.2.0-rc.10" ]

  # 5. Upgrading to --channel dev installs v0.3.0-dev.1, updates saved channel, and prunes clean old version dir.
  POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$home" --channel dev >/dev/null
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.3.0-dev.1" ]
  [ "$(cat "$home/.pobr/channel")" = "dev" ]
  [ ! -e "$dest_rc10" ]

  # 6. Old version dir containing a user file is preserved during upgrade pruning.
  dest_dev="$home/.pobr/v0.3.0-dev.1-$target"
  printf 'user-build\n' > "$dest_dev/custom.json"
  POBR_TEST_LATEST_TAG=v0.2.0 \
    run_installer "$shell" "$home" --channel stable >/dev/null
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.2.0" ]
  [ "$(cat "$home/.pobr/channel")" = "stable" ]
  [ -f "$dest_dev/custom.json" ]
  rm -rf "$dest_dev"

  # 7. Switching channel to beta when beta also resolves to v0.2.0 skips download and updates saved channel.
  out=$(POBR_TEST_FORBID_DOWNLOAD=1 POBR_TEST_RELEASES_JSON="$tmp/releases-with-stable.json" \
    run_installer "$shell" "$home" -c beta)
  printf '%s\n' "$out" | grep -Fq 'already up to date'
  [ "$(cat "$home/.pobr/channel")" = "beta" ]

  # 8. --version installs exact tag (accepting bare semver without v prefix), overrides POBR_CHANNEL, and preserves saved channel.
  POBR_CHANNEL=dev \
    run_installer "$shell" "$home" --version 0.2.0-rc.2 >/dev/null
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.2.0-rc.2" ]
  [ "$(cat "$home/.pobr/channel")" = "beta" ]
  [ ! -e "$home/.pobr/v0.2.0-$target" ]

  # 9. POBR_CHANNEL and POBR_VERSION env vars work when CLI flags are omitted.
  POBR_CHANNEL=rc POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$home" >/dev/null
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.2.0-rc.10" ]
  POBR_VERSION=v0.2.0-rc.2 \
    run_installer "$shell" "$home" >/dev/null
  [ "$(HOME="$home" "$home/.pobr/bin/pobr" --version)" = "pobr 0.2.0-rc.2" ]

  # 10. Missing platform binary fails clearly without silently downgrading.
  missing_home="$tmp/missing-$shell"
  mkdir -p "$missing_home"
  status=0
  out=$(POBR_TEST_RELEASES_JSON="$tmp/releases-missing-platform.json" \
    run_installer "$shell" "$missing_home" --channel beta 2>&1) || status=$?
  [ "$status" -eq 1 ]
  printf '%s\n' "$out" | grep -Fq "v0.2.1-rc.1 does not include a prebuilt CLI for $target"
  [ ! -e "$missing_home/.pobr/bin/pobr" ]

  # 11. GitHub API HTTP 403/429 stops immediately with a clear rate-limit message.
  rl_home="$tmp/ratelimit-$shell"
  mkdir -p "$rl_home"
  status=0
  out=$(POBR_TEST_API_CODE=403 POBR_TEST_RELEASES_JSON="$tmp/releases-pre-stable.json" \
    run_installer "$shell" "$rl_home" --channel beta 2>&1) || status=$?
  [ "$status" -eq 1 ]
  printf '%s\n' "$out" | grep -Fq 'HTTP 403'
  printf '%s\n' "$out" | grep -Fq -- '--version'

  # 12. Bad checksum rejected cleanly.
  bad_home="$tmp/bad-$shell"
  mkdir -p "$bad_home"
  printf 'corrupt' > "$dist/v0.2.0-rc.10/pobr-data-v0.2.0-rc.10.tar.gz"
  status=0
  run_installer "$shell" "$bad_home" --version v0.2.0-rc.10 >/dev/null 2>&1 || status=$?
  cp "$tmp/data-rc10.orig" "$dist/v0.2.0-rc.10/pobr-data-v0.2.0-rc.10.tar.gz"
  [ "$status" -eq 1 ]
  [ ! -e "$bad_home/.pobr/bin/pobr" ]

  # 13a. Non-managed regular file at ~/.pobr/bin/pobr is refused and untouched.
  foreign="$tmp/foreign-$shell"
  mkdir -p "$foreign/.pobr/bin"
  printf '#!/bin/sh\necho custom\n' > "$foreign/.pobr/bin/pobr"
  status=0
  run_installer "$shell" "$foreign" --version v0.2.0-rc.10 >/dev/null 2>&1 || status=$?
  [ "$status" -eq 1 ]
  grep -Fxq 'echo custom' "$foreign/.pobr/bin/pobr"

  # 13b. Symlinked ~/.pobr/bin/pobr is refused and untouched.
  sym="$tmp/sym-$shell"
  mkdir -p "$sym/.pobr/bin"
  ln -s /bin/true "$sym/.pobr/bin/pobr"
  status=0
  run_installer "$shell" "$sym" --version v0.2.0-rc.10 >/dev/null 2>&1 || status=$?
  [ "$status" -eq 1 ]
  [ -L "$sym/.pobr/bin/pobr" ]

  # 14. Modified active $dest is detected (not treated as up to date), refused, and untouched.
  dest_active="$home/.pobr/v0.2.0-rc.2-$target"
  printf 'tampered\n' >> "$dest_active/game-pack.json"
  status=0
  run_installer "$shell" "$home" --version v0.2.0-rc.2 >/dev/null 2>&1 || status=$?
  [ "$status" -eq 1 ]
  grep -Fq 'tampered' "$dest_active/game-pack.json"

  # 15. Invalid arguments exit 2 without needing external tools.
  for bad_args in \
    "--channel" \
    "--channel=bogus" \
    "--version" \
    "--version=v0.1.14" \
    "--version=v0.2.0-" \
    "--version=../evil" \
    "--channel beta --version v0.2.0"; do
    status=0
    # shellcheck disable=SC2086
    env -i PATH=/dev/null "$(command -v "$shell")" -s -- $bad_args < "$installer" >/dev/null 2>&1 || status=$?
    [ "$status" -eq 2 ]
  done
done

printf 'install.sh offline checks passed (sh, bash)\n'
