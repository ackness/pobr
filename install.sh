#!/bin/sh
# Install or update the published PoBR CLI and its matching data without modifying shell profiles.
set -eu

usage() {
  printf '%s\n' \
    'Install or update the published PoBR CLI and matching game data for Linux or macOS.' \
    '' \
    'Usage:' \
    '  install.sh [--channel <stable|beta|dev>] [--version <tag>] [--force]' \
    '' \
    'Options:' \
    '  -c, --channel <name>  Release channel: stable (default on fresh install),' \
    '                        beta (includes rc), or dev. "rc" aliases "beta".' \
    '                        Re-running without flags reuses the last channel. (env: POBR_CHANNEL)' \
    '  -v, --version <tag>   Install a specific v0.2+ release tag, e.g. v0.2.0-rc.2.' \
    '                        (env: POBR_VERSION)' \
    '  -f, --force           Re-download and re-verify even if already up to date.' \
    '  -h, --help            Show this help message.'
}

usage_err() {
  printf 'PoBR: %s\n' "$*" >&2
  exit 2
}

fail() {
  printf 'PoBR: %s\n' "$*" >&2
  exit 1
}

is_uint_no_lz() {
  case "$1" in
    0) return 0 ;;
    ''|0*|*[!0-9]*) return 1 ;;
    *) return 0 ;;
  esac
}

validate_version() {
  raw=${1#v}
  case "$raw" in
    ''|*[!0-9A-Za-z.-]*) usage_err "Invalid version '$1'. Expected a v0.2+ SemVer tag such as v0.2.0 or v0.2.0-rc.2." ;;
  esac

  core=${raw%%-*}
  case "$raw" in
    *-*)
      pre=${raw#*-}
      [ -n "$pre" ] || usage_err "Invalid version '$1'. Prerelease suffix must not be empty."
      ;;
    *) pre= ;;
  esac

  maj=${core%%.*}
  rest=${core#*.}
  if [ "$rest" = "$core" ]; then
    usage_err "Invalid version '$1'. Expected major.minor.patch."
  fi
  min=${rest%%.*}
  pat=${rest#*.}
  if [ "$pat" = "$rest" ]; then
    usage_err "Invalid version '$1'. Expected major.minor.patch."
  fi
  case "$pat" in
    *.*) usage_err "Invalid version '$1'. Expected major.minor.patch." ;;
  esac

  is_uint_no_lz "$maj" && is_uint_no_lz "$min" && is_uint_no_lz "$pat" ||
    usage_err "Invalid version '$1'. Expected numeric major.minor.patch without leading zeros."

  if [ -n "$pre" ]; then
    rem=$pre
    while :; do
      seg=${rem%%.*}
      case "$seg" in
        ''|*[!0-9A-Za-z-]*) usage_err "Invalid prerelease identifier in '$1'." ;;
        0[0-9]*)
          case "$seg" in
            *[!0-9]*) ;;
            *) usage_err "Numeric prerelease identifiers must not have leading zeros in '$1'." ;;
          esac
          ;;
      esac
      if [ "$seg" = "$rem" ]; then
        break
      fi
      rem=${rem#*.}
    done
  fi

  if [ "$maj" = "0" ]; then
    case "$min" in
      0|1) usage_err "Version v$raw is older than v0.2.0. Use the legacy v0.1 installer at https://pobr.win/install.sh instead." ;;
    esac
  fi

  tag="v$raw"
}

normalize_channel() {
  case "$1" in
    stable|beta|dev) channel=$1 ;;
    rc) channel=beta ;;
    *) usage_err "Unknown channel '$1'. Use stable, beta (includes rc), or dev." ;;
  esac
}

parse_args() {
  cli_channel=
  cli_version=
  force=0
  while [ "$#" -gt 0 ]; do
    case "$1" in
      -h|--help)
        usage
        exit 0
        ;;
      -c|--channel)
        [ "$#" -ge 2 ] && [ -n "$2" ] || usage_err "Missing value for $1."
        cli_channel=$2
        shift 2
        ;;
      --channel=*)
        cli_channel=${1#*=}
        [ -n "$cli_channel" ] || usage_err "Missing value for --channel."
        shift
        ;;
      -v|--version)
        [ "$#" -ge 2 ] && [ -n "$2" ] || usage_err "Missing value for $1."
        cli_version=$2
        shift 2
        ;;
      --version=*)
        cli_version=${1#*=}
        [ -n "$cli_version" ] || usage_err "Missing value for --version."
        shift
        ;;
      -f|--force)
        force=1
        shift
        ;;
      *)
        usage_err "Unknown option '$1'. Run with --help for usage."
        ;;
    esac
  done

  if [ -n "$cli_channel" ] && [ -n "$cli_version" ]; then
    usage_err "Cannot combine --channel and --version."
  fi

  channel=
  tag=
  if [ -n "$cli_version" ]; then
    validate_version "$cli_version"
  elif [ -n "$cli_channel" ]; then
    normalize_channel "$cli_channel"
  elif [ -n "${POBR_VERSION:-}" ]; then
    validate_version "$POBR_VERSION"
  elif [ -n "${POBR_CHANNEL:-}" ]; then
    normalize_channel "$POBR_CHANNEL"
  fi
}

select_release_tag() {
  # Depth-aware POSIX awk JSON scanner + SemVer 2.0.0 channel selector.
  LC_ALL=C awk -v want="$1" '
    function is_digits(s) { return s ~ /^[0-9]+$/ }
    function no_lz(s) { return s == "0" || s ~ /^[1-9][0-9]*$/ }

    function parse_semver(t, out,    raw, dash, core, pre, n, p, i, parts, id1) {
      if (substr(t, 1, 1) != "v") return 0
      raw = substr(t, 2)
      if (raw !~ /^[0-9A-Za-z.-]+$/) return 0
      dash = index(raw, "-")
      if (dash > 0) {
        core = substr(raw, 1, dash - 1)
        pre = substr(raw, dash + 1)
        if (pre == "") return 0
      } else {
        core = raw
        pre = ""
      }
      n = split(core, p, ".")
      if (n != 3 || !no_lz(p[1]) || !no_lz(p[2]) || !no_lz(p[3])) return 0
      if ((p[1] + 0) == 0 && (p[2] + 0) < 2) return 0
      if (pre != "") {
        n = split(pre, parts, ".")
        for (i = 1; i <= n; i++) {
          if (parts[i] == "" || parts[i] !~ /^[0-9A-Za-z-]+$/) return 0
          if (is_digits(parts[i]) && !no_lz(parts[i])) return 0
        }
        id1 = tolower(parts[1])
        if (id1 ~ /^(rc|beta)([0-9]*)$/) out["class"] = "beta"
        else if (id1 ~ /^(dev|alpha|nightly|canary)([0-9]*)$/) out["class"] = "dev"
        else return 0
      } else {
        out["class"] = "stable"
      }
      out["maj"] = p[1] + 0
      out["min"] = p[2] + 0
      out["pat"] = p[3] + 0
      out["pre"] = pre
      return 1
    }

    function cmp_semver(a, b,    na, nb, pa, pb, lim, i, da, db) {
      if (a["maj"] != b["maj"]) return a["maj"] - b["maj"]
      if (a["min"] != b["min"]) return a["min"] - b["min"]
      if (a["pat"] != b["pat"]) return a["pat"] - b["pat"]
      if (a["pre"] == "" && b["pre"] == "") return 0
      if (a["pre"] == "") return 1
      if (b["pre"] == "") return -1
      na = split(a["pre"], pa, ".")
      nb = split(b["pre"], pb, ".")
      lim = na < nb ? na : nb
      for (i = 1; i <= lim; i++) {
        if (pa[i] == pb[i]) continue
        da = is_digits(pa[i])
        db = is_digits(pb[i])
        if (da && db) return (pa[i] + 0) - (pb[i] + 0)
        if (da && !db) return -1
        if (!da && db) return 1
        return pa[i] < pb[i] ? -1 : 1
      }
      return na - nb
    }

    function consider(t, d, pr,    cand, cls) {
      if (d == "true" || t == "") return
      if (!parse_semver(t, cand)) return
      cls = cand["class"]
      if (cls == "stable" && pr == "true") cls = "beta"
      if (want == "stable" && cls != "stable") return
      if (want == "beta" && cls != "stable" && cls != "beta") return
      if (want == "dev" && cls != "stable" && cls != "beta" && cls != "dev") return
      if (!has_best || cmp_semver(cand, best) > 0) {
        has_best = 1
        best_tag = t
        best["maj"] = cand["maj"]
        best["min"] = cand["min"]
        best["pat"] = cand["pat"]
        best["pre"] = cand["pre"]
      }
    }

    BEGIN {
      depth = 0; arr_depth = 0
      in_str = 0; esc = 0; str = ""
      want_colon = 0; want_val = 0; cur_key = ""
      word = ""; in_word = 0
      has_best = 0; best_tag = ""
    }

    {
      len = length($0)
      for (i = 1; i <= len; i++) {
        c = substr($0, i, 1)
        if (in_str) {
          if (esc) { str = str c; esc = 0; continue }
          if (c == "\\") { esc = 1; continue }
          if (c == "\"") {
            in_str = 0
            if (depth == 1 && arr_depth == 1) {
              if (want_val) {
                if (cur_key == "tag_name") tag = str
                want_val = 0; cur_key = ""
              } else {
                cur_key = str; want_colon = 1
              }
            }
          } else {
            str = str c
          }
          continue
        }

        if (in_word) {
          if (c ~ /[A-Za-z0-9._+-]/) {
            word = word c
            continue
          }
          in_word = 0
          if (depth == 1 && arr_depth == 1 && want_val) {
            if (cur_key == "draft") draft = word
            else if (cur_key == "prerelease") prerelease = word
            want_val = 0; cur_key = ""
          }
        }

        if (c == "\"") {
          in_str = 1; str = ""
        } else if (c == "[") {
          if (depth == 1 && arr_depth == 1 && want_val) { want_val = 0; cur_key = "" }
          arr_depth++
        } else if (c == "]") {
          arr_depth--
        } else if (c == "{") {
          if (depth == 1 && arr_depth == 1 && want_val) { want_val = 0; cur_key = "" }
          depth++
          if (depth == 1 && arr_depth == 1) {
            tag = ""; draft = ""; prerelease = ""
            want_colon = 0; want_val = 0; cur_key = ""
          }
        } else if (c == "}") {
          if (depth == 1 && arr_depth == 1) consider(tag, draft, prerelease)
          depth--
        } else if (c == ":") {
          if (depth == 1 && arr_depth == 1 && want_colon) { want_colon = 0; want_val = 1 }
        } else if (c == ",") {
          if (depth == 1 && arr_depth == 1) { want_colon = 0; want_val = 0; cur_key = "" }
        } else if (c ~ /[A-Za-z0-9._+-]/) {
          in_word = 1; word = c
        }
      }
      if (in_word) {
        in_word = 0
        if (depth == 1 && arr_depth == 1 && want_val) {
          if (cur_key == "draft") draft = word
          else if (cur_key == "prerelease") prerelease = word
          want_val = 0; cur_key = ""
        }
      }
    }

    END {
      if (has_best) print best_tag
    }
  ' "$2"
}

resolve_stable_tag() {
  headers="$tmp/latest.headers"
  code=$(curl -qsS --head --proto '=https' --max-time 30 \
    -D "$headers" -o /dev/null -w '%{http_code}' \
    "https://github.com/ackness/pobr/releases/latest") ||
    fail "Failed to query the latest stable release."

  case "$code" in
    301|302) ;;
    404)
      fail "No stable v0.2+ release is published yet. Run with --channel beta to install the latest release candidate."
      ;;
    403|429)
      fail "GitHub rejected the release lookup (HTTP $code). Pass --version <tag> to install a specific release."
      ;;
    *)
      fail "Unexpected response (HTTP $code) while querying the latest stable release."
      ;;
  esac

  loc=$(LC_ALL=C awk '
    {
      line = $0
      sub(/\r$/, "", line)
      if (tolower(substr(line, 1, 9)) == "location:") {
        val = substr(line, 10)
        sub(/^[ \t]+/, "", val)
        loc = val
      }
    }
    END { print loc }
  ' "$headers")

  case "$loc" in
    */releases/tag/*)
      latest_tag=${loc##*/releases/tag/}
      latest_tag=${latest_tag%%\?*}
      latest_tag=${latest_tag%%#*}
      ;;
    *)
      fail "Could not determine the latest stable release tag from GitHub."
      ;;
  esac

  # Reject pre-v0.2 stable releases (e.g. v0.1.14) and any non-stable tag.
  case "$latest_tag" in
    *-*)
      fail "Latest GitHub release ($latest_tag) is not a stable release. Run with --channel beta instead."
      ;;
  esac
  raw=${latest_tag#v}
  maj=${raw%%.*}
  rest=${raw#*.}
  min=${rest%%.*}
  pat=${rest#*.}
  if [ "$latest_tag" = "$raw" ] || [ "$rest" = "$raw" ] || [ "$pat" = "$rest" ]; then
    fail "Unexpected stable release tag '$latest_tag'."
  fi
  case "$pat" in
    *.*) fail "Unexpected stable release tag '$latest_tag'." ;;
  esac
  is_uint_no_lz "$maj" && is_uint_no_lz "$min" && is_uint_no_lz "$pat" ||
    fail "Unexpected stable release tag '$latest_tag'."
  if [ "$maj" = "0" ]; then
    case "$min" in
      0|1) fail "No stable v0.2+ release is published yet (latest stable is $latest_tag). Run with --channel beta to install the latest release candidate." ;;
    esac
  fi

  tag=$latest_tag
}

resolve_channel_tag() {
  if [ "$channel" = "stable" ]; then
    resolve_stable_tag
    return
  fi

  releases_json="$tmp/releases.json"
  code=$(curl -qsSL --proto '=https' --proto-redir '=https' --max-time 30 --max-filesize 2097152 \
    -H 'Accept: application/vnd.github+json' \
    -H 'X-GitHub-Api-Version: 2022-11-28' \
    -o "$releases_json" -w '%{http_code}' \
    "https://api.github.com/repos/ackness/pobr/releases?per_page=50") ||
    fail "Failed to query GitHub releases for channel '$channel'."

  case "$code" in
    200) ;;
    403|429)
      fail "GitHub API rate limit or access block (HTTP $code). Pass --version <tag> to bypass API lookup."
      ;;
    *)
      fail "Failed to query GitHub releases (HTTP $code). Pass --version <tag> to install a specific release."
      ;;
  esac

  tag=$(select_release_tag "$channel" "$releases_json")
  [ -n "$tag" ] || fail "No eligible v0.2+ release found for channel '$channel'."
}

download_asset() {
  file=$1
  code=$(curl -qsSL --proto '=https' --proto-redir '=https' --max-time 180 --max-filesize 67108864 \
    -o "$file" -w '%{http_code}' \
    "https://github.com/ackness/pobr/releases/download/$tag/$file") ||
    fail "Failed to download $file for $tag."

  case "$code" in
    200) ;;
    404)
      if [ "$file" = "SHA256SUMS" ]; then
        fail "Release $tag was not found or has no SHA256SUMS."
      fi
      fail "Asset $file was not found in release $tag."
      ;;
    403|429)
      fail "GitHub rejected the download for $tag/$file (HTTP $code)."
      ;;
    *)
      fail "Failed to download $file for $tag (HTTP $code)."
      ;;
  esac
}

lookup_digest() {
  LC_ALL=C awk -v file="$1" '
    NF == 2 && $2 == file && length($1) == 64 && $1 ~ /^[0-9a-fA-F]+$/ {
      count++
      digest = tolower($1)
    }
    END {
      if (count == 1) print digest
    }
  ' SHA256SUMS
}

sha256_check() {
  if [ "$sha_tool" = "sha256sum" ]; then
    sha256sum -c -
  else
    shasum -a 256 -c -
  fi
}

sha256_write() {
  if [ "$sha_tool" = "sha256sum" ]; then
    sha256sum "$@"
  else
    shasum -a 256 "$@"
  fi
}

read_saved_channel() {
  [ -f "$app/channel" ] && [ ! -L "$app/channel" ] || return 1
  saved=
  IFS= read -r saved < "$app/channel" || [ -n "$saved" ] || return 1
  case "$saved" in
    stable|beta|dev) printf '%s\n' "$saved" ;;
    *) return 1 ;;
  esac
}

save_channel() {
  [ "$1" = "stable" ] || [ "$1" = "beta" ] || [ "$1" = "dev" ] || return 0
  if [ -L "$app/channel" ]; then
    return 0
  fi
  ch_tmp=$(mktemp "$app/.channel.XXXXXXXX")
  printf '%s\n' "$1" > "$ch_tmp"
  mv -f "$ch_tmp" "$app/channel"
}

is_already_installed() {
  [ "$force" -eq 0 ] || return 1
  [ -f "$bin/pobr" ] && [ ! -L "$bin/pobr" ] || return 1
  grep -Fxq "$marker" "$bin/pobr" || return 1
  grep -Fxq "root=\"\$HOME/.pobr/$tag-$target\"" "$bin/pobr" || return 1
  [ -d "$dest" ] && [ ! -L "$dest" ] || return 1
  [ -f "$dest/.pobr-checksums" ] && [ ! -L "$dest/.pobr-checksums" ] || return 1

  for f in $payload_files; do
    [ -f "$dest/$f" ] && [ ! -L "$dest/$f" ] || return 1
  done
  [ -x "$dest/pobr" ] || return 1
  [ "$(LC_ALL=C awk '
    NF == 2 && length($1) == 64 && $1 ~ /^[0-9a-fA-F]+$/ &&
      $2 ~ /^(pobr|LICENSE|game-pack\.json|locale-en\.json|locale-zh-CN\.json|locale-zh-TW\.json)$/ {
      total++
      if (!seen[$2]++) uniq++
    }
    END { print (total == 6 && uniq == 6) ? "ok" : "bad" }
  ' "$dest/.pobr-checksums")" = "ok" ] || return 1
  (cd "$dest" && sha256_check >/dev/null 2>&1) < "$dest/.pobr-checksums" || return 1
  [ "$("$dest/pobr" --version 2>/dev/null || true)" = "pobr ${tag#v}" ] || return 1
  "$dest/pobr" doctor --pack "$dest/game-pack.json" >/dev/null 2>&1 || return 1
}

prune_old_versions() {
  for old_dir in "$app"/v*-"$target"; do
    [ "$old_dir" != "$dest" ] || continue
    [ -d "$old_dir" ] && [ ! -L "$old_dir" ] || continue
    [ -f "$old_dir/pobr" ] && [ -f "$old_dir/game-pack.json" ] || continue
    safe=1
    for entry in "$old_dir"/* "$old_dir"/.*; do
      [ -e "$entry" ] || [ -L "$entry" ] || continue
      name=${entry##*/}
      case "$name" in
        .|..) continue ;;
        pobr|LICENSE|game-pack.json|locale-en.json|locale-zh-CN.json|locale-zh-TW.json|.pobr-checksums)
          [ ! -L "$entry" ] || { safe=0; break; }
          ;;
        *) safe=0; break ;;
      esac
    done
    if [ "$safe" -eq 1 ]; then
      rm -rf "$old_dir"
      printf 'Removed old version: %s\n' "$old_dir"
    fi
  done
}

install_pobr() (
  umask 077
  payload_files='pobr LICENSE game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json'
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) target=x86_64-unknown-linux-musl ;;
    Linux-aarch64|Linux-arm64) target=aarch64-unknown-linux-musl ;;
    Darwin-x86_64) target=x86_64-apple-darwin ;;
    Darwin-arm64) target=aarch64-apple-darwin ;;
    *) fail "Use Linux or macOS on x86-64 or ARM64." ;;
  esac
  if command -v sha256sum >/dev/null; then
    sha_tool=sha256sum
  else
    command -v shasum >/dev/null || fail "Install sha256sum or shasum first."
    sha_tool=shasum
  fi

  case "${HOME:-}" in /*) ;; *) fail 'Set HOME to an absolute path.' ;; esac
  # The v0.1 uninstaller owns ~/.local/bin/pobr and ~/.local/share/pobr/data.
  app="$HOME/.pobr"
  bin="$app/bin"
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

  resolved_via=version
  if [ -z "$tag" ]; then
    if [ -z "$channel" ]; then
      channel=$(read_saved_channel || printf 'stable')
    fi
    resolved_via=$channel
    resolve_channel_tag
  fi

  dest="$app/$tag-$target"
  if is_already_installed; then
    if [ "$resolved_via" != "version" ]; then
      save_channel "$resolved_via"
      printf 'PoBR %s (%s, channel: %s) is already up to date.\n' "$tag" "$target" "$resolved_via"
    else
      printf 'PoBR %s (%s) is already up to date.\n' "$tag" "$target"
    fi
    prune_old_versions
    exit 0
  fi

  cli="pobr-$tag-$target.tar.gz"
  data="pobr-data-$tag.tar.gz"
  if [ "$resolved_via" = "version" ]; then
    printf 'Downloading PoBR %s (%s)\n' "$tag" "$target"
  else
    printf 'Downloading PoBR %s (%s, channel: %s)\n' "$tag" "$target" "$resolved_via"
  fi

  download_asset SHA256SUMS
  cli_sha=$(lookup_digest "$cli")
  if [ "${#cli_sha}" -ne 64 ]; then
    fail "Release $tag does not include a prebuilt CLI for $target. Check https://github.com/ackness/pobr/releases/tag/$tag or pass --version <tag>."
  fi
  data_sha=$(lookup_digest "$data")
  [ "${#data_sha}" -eq 64 ] || fail "Missing or duplicate digest for $data in $tag SHA256SUMS."

  download_asset "$cli"
  printf '%s  %s\n' "$cli_sha" "$cli" | sha256_check
  download_asset "$data"
  printf '%s  %s\n' "$data_sha" "$data" | sha256_check

  mkdir runtime
  tar -xzf "$cli" -C runtime pobr LICENSE
  tar -xzf "$data" -C runtime game-pack.json locale-en.json locale-zh-CN.json locale-zh-TW.json
  [ "$(runtime/pobr --version)" = "pobr ${tag#v}" ] || fail 'Unexpected CLI version.'
  runtime/pobr doctor --pack runtime/game-pack.json
  (cd runtime && sha256_write $payload_files > .pobr-checksums)
  if [ -e "$dest" ] || [ -L "$dest" ]; then
    [ -d "$dest" ] && [ ! -L "$dest" ] && [ -x "$dest/pobr" ] || fail "Check the existing installation at $dest"
    for file in runtime/*; do
      old="$dest/${file##*/}"
      [ -f "$old" ] && [ ! -L "$old" ] && cmp -s "$file" "$old" || fail "Modified installation at $dest"
    done
    if [ ! -L "$dest/.pobr-checksums" ]; then
      cp runtime/.pobr-checksums "$dest/.pobr-checksums"
    fi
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
  if [ "$resolved_via" != "version" ]; then
    save_channel "$resolved_via"
  fi
  prune_old_versions
  printf 'Installed %s/pobr (%s)\nGame data: %s\n' "$bin" "$tag" "$dest"
  if [ "$(command -v pobr || true)" != "$bin/pobr" ]; then
    printf '%s\n' 'Use this version in your shell: export PATH="$HOME/.pobr/bin:$PATH"'
  fi
)

main() {
  parse_args "$@"
  install_pobr </dev/null
}

# A truncated download must not start an installation.
main "$@"
