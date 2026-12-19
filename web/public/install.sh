#!/bin/sh
# Standalone installer for the PoBR CLI (`pobr`) and verified PoE2 game data.
# Usage: curl -fsSL https://pobr.win/install.sh | sh
set -eu

REPO_URL="https://github.com/ackness/pobr"

TMP_DIR=""
BIN_TMP=""
BIN_BACKUP=""
BIN_BACKUP_TMP=""
BIN_TARGET=""
BIN_INSTALLED=0
DATA_STAGE=""
DATA_BACKUP_DIR=""
DATA_TARGET=""
DATA_INSTALLED=0

say() {
  printf '%s\n' "$*"
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

cleanup() {
  if [ -n "${DATA_BACKUP_DIR:-}" ] && { [ -e "${DATA_BACKUP_DIR}/prev" ] || [ -L "${DATA_BACKUP_DIR}/prev" ]; } && [ -n "${DATA_TARGET:-}" ]; then
    if [ -e "$DATA_TARGET" ] || [ -L "$DATA_TARGET" ]; then
      rm -rf "$DATA_TARGET" 2>/dev/null || true
    fi
    mv "${DATA_BACKUP_DIR}/prev" "$DATA_TARGET" 2>/dev/null || true
  elif [ "${DATA_INSTALLED:-0}" -eq 1 ] && [ -n "${DATA_TARGET:-}" ]; then
    rm -rf "$DATA_TARGET" 2>/dev/null || true
  fi
  if [ -n "${DATA_BACKUP_DIR:-}" ] && [ -d "$DATA_BACKUP_DIR" ]; then
    rm -rf "$DATA_BACKUP_DIR" 2>/dev/null || true
  fi
  DATA_INSTALLED=0
  DATA_BACKUP_DIR=""
  DATA_TARGET=""
  if [ "${BIN_INSTALLED:-0}" -eq 1 ] && [ -n "${BIN_TARGET:-}" ]; then
    if [ -n "${BIN_BACKUP:-}" ] && { [ -e "$BIN_BACKUP" ] || [ -L "$BIN_BACKUP" ]; }; then
      mv -f "$BIN_BACKUP" "$BIN_TARGET" 2>/dev/null || true
    else
      rm -f "$BIN_TARGET" 2>/dev/null || true
    fi
  fi
  if [ -n "${BIN_BACKUP:-}" ] && { [ -e "$BIN_BACKUP" ] || [ -L "$BIN_BACKUP" ]; }; then
    rm -f "$BIN_BACKUP" 2>/dev/null || true
  fi
  if [ -n "${BIN_BACKUP_TMP:-}" ] && { [ -e "$BIN_BACKUP_TMP" ] || [ -L "$BIN_BACKUP_TMP" ]; }; then
    rm -f "$BIN_BACKUP_TMP" 2>/dev/null || true
  fi
  BIN_INSTALLED=0
  BIN_BACKUP=""
  BIN_BACKUP_TMP=""
  BIN_TARGET=""
  if [ -n "${DATA_STAGE:-}" ] && [ -d "$DATA_STAGE" ]; then
    rm -rf "$DATA_STAGE" 2>/dev/null || true
  fi
  DATA_STAGE=""
  if [ -n "${BIN_TMP:-}" ] && [ -e "$BIN_TMP" ]; then
    rm -f "$BIN_TMP" 2>/dev/null || true
  fi
  BIN_TMP=""
  if [ -n "${TMP_DIR:-}" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR" 2>/dev/null || true
  fi
  TMP_DIR=""
}

usage() {
  cat <<'EOF'
Install, upgrade, clean up, or uninstall `pobr` (Path of Building in Rust CLI)
and verified PoE2 game data.

Usage:
  install.sh [options]

Options:
  --upgrade            Upgrade an existing `pobr` installation (skips download if up to date)
  --clean              Remove leftover temporary staging, backup, and lock files only
  --uninstall          Uninstall `pobr` binary, game data (unless --no-data), and temp files
  --force              Force reinstall during --upgrade, or force data removal during --uninstall
  --version <vX.Y.Z>   Release tag to install or upgrade to (default: latest release; env: POBR_VERSION)
  --bin-dir <dir>      Directory for the `pobr` binary (default: ~/.local/bin; env: POBR_INSTALL_DIR)
  --data-dir <dir>     Directory for game data (default: ${XDG_DATA_HOME:-~/.local/share}/pobr/data; env: POBR_DATA_DIR)
  --no-data            Skip game data during install/upgrade, or keep game data during --uninstall
  --from-dir <dir>     Offline install/upgrade from a local directory with SHA256SUMS and tarballs
  -h, --help           Show this help message and exit

Examples:
  curl -fsSL https://pobr.win/install.sh | sh
  curl -fsSL https://pobr.win/install.sh | sh -s -- --upgrade
  curl -fsSL https://pobr.win/install.sh | sh -s -- --version v0.1.9
  curl -fsSL https://pobr.win/install.sh | sh -s -- --no-data --bin-dir /usr/local/bin
  curl -fsSL https://pobr.win/install.sh | sh -s -- --clean
  curl -fsSL https://pobr.win/install.sh | sh -s -- --uninstall
EOF
}

strip_trailing_slashes() {
  _path="$1"
  while [ "${#_path}" -gt 1 ]; do
    case "$_path" in
      */) _path="${_path%/}" ;;
      *) break ;;
    esac
  done
  printf '%s\n' "$_path"
}

validate_version() {
  _ver="$1"
  case "$_ver" in
    *[!0-9A-Za-z._+-]* | *..* | "" | v)
      die "invalid release version: $_ver (expected vX.Y.Z)"
      ;;
    v[0-9]*.[0-9]*.[0-9]*)
      return 0
      ;;
    *)
      die "invalid release version: $_ver (expected vX.Y.Z)"
      ;;
  esac
}

validate_patch() {
  _patch="$1"
  case "$_patch" in
    *[!0-9A-Za-z._-]* | *..* | "" | .* | *.)
      die "invalid patch version in CURRENT: $_patch"
      ;;
  esac
}

validate_dir_path() {
  _flag="$1"
  _dir="$2"
  case "$_dir" in
    "" | / | . | ..)
      die "refusing unsafe ${_flag} path: ${_dir}"
      ;;
  esac
}

detect_installed_version() {
  _bin="$1"
  [ -x "$_bin" ] || return 1
  _out="$("$_bin" --version 2>/dev/null || true)"
  _ver="$(printf '%s\n' "$_out" | awk 'NR == 1 { print $2; exit }')"
  case "$_ver" in
    [0-9]*) _ver="v${_ver}" ;;
  esac
  case "$_ver" in
    *[!0-9A-Za-z._+-]* | *..* | "" | v)
      return 1
      ;;
    v[0-9]*.[0-9]*.[0-9]*)
      printf '%s\n' "$_ver"
      return 0
      ;;
    *)
      return 1
      ;;
  esac
}

read_data_release() {
  _dir="$1"
  _marker="${_dir}/.pobr-release"
  if [ -f "$_marker" ] && [ ! -L "$_marker" ]; then
    awk 'NR == 1 { sub(/\r$/, ""); gsub(/^[ \t]+|[ \t]+$/, ""); print; exit }' "$_marker"
  fi
}

is_pobr_data_dir() {
  _dir="$1"
  if [ -f "${_dir}/.pobr-release" ] && [ ! -L "${_dir}/.pobr-release" ]; then
    return 0
  fi
  if [ -f "${_dir}/CURRENT" ] && [ ! -L "${_dir}/CURRENT" ] && [ -d "${_dir}/overlay-common" ]; then
    return 0
  fi
  if [ -f "${_dir}/manifest.json" ] && [ ! -L "${_dir}/manifest.json" ] \
    && grep -q '"poe_version"' "${_dir}/manifest.json" 2>/dev/null; then
    return 0
  fi
  return 1
}

resolve_dir_physical() {
  _dir="$1"
  if [ -d "$_dir" ]; then
    (cd -P -- "$_dir" 2>/dev/null && pwd -P) || printf '%s\n' "$_dir"
  else
    printf '%s\n' "$_dir"
  fi
}

sanitized_user_suffix() {
  _raw="${USER:-${LOGNAME:-${USERNAME:-}}}"
  _clean="$(printf '%s' "$_raw" | LC_ALL=C tr -cd 'A-Za-z0-9_-' | cut -c1-32)"
  if [ -n "$_clean" ]; then
    printf '%s\n' "$_clean"
  else
    printf '%s\n' "default"
  fi
}

clean_leftovers() {
  _bin_dir="$1"
  _data_dir="$2"
  _tmp_root="$3"
  _active_tmp="${4:-}"
  _removed=0

  if [ -n "$_bin_dir" ] && [ -d "$_bin_dir" ]; then
    for _item in "$_bin_dir"/.pobr.tmp.* "$_bin_dir"/.pobr.bak.*; do
      if [ -e "$_item" ] || [ -L "$_item" ]; then
        if rm -f "$_item" 2>/dev/null; then
          _removed=$((_removed + 1))
        fi
      fi
    done
  fi

  if [ -n "$_data_dir" ]; then
    _data_parent="$(dirname "$_data_dir")"
    if [ -d "$_data_parent" ]; then
      for _item in "$_data_parent"/.pobr-data.stage.* "$_data_parent"/.pobr-data.bak.*; do
        if [ -d "$_item" ] && [ ! -L "$_item" ]; then
          if rm -rf "$_item" 2>/dev/null; then
            _removed=$((_removed + 1))
          fi
        fi
      done
    fi
  fi

  if [ -n "$_tmp_root" ] && [ -d "$_tmp_root" ]; then
    for _item in "$_tmp_root"/pobr-install.*; do
      if [ -n "$_active_tmp" ] && [ "$_item" = "$_active_tmp" ]; then
        continue
      fi
      if [ -d "$_item" ] && [ ! -L "$_item" ]; then
        if rm -rf "$_item" 2>/dev/null; then
          _removed=$((_removed + 1))
        fi
      fi
    done
    _lock_tmp="${_tmp_root}/pobr-locks-$(sanitized_user_suffix)"
    if [ -d "$_lock_tmp" ] && [ ! -L "$_lock_tmp" ]; then
      if rm -rf "$_lock_tmp" 2>/dev/null; then
        _removed=$((_removed + 1))
      fi
    fi
  fi

  if [ -n "${XDG_RUNTIME_DIR:-}" ]; then
    _lock_rt="$(strip_trailing_slashes "$XDG_RUNTIME_DIR")/pobr-locks"
    if [ -d "$_lock_rt" ] && [ ! -L "$_lock_rt" ]; then
      if rm -rf "$_lock_rt" 2>/dev/null; then
        _removed=$((_removed + 1))
      fi
    fi
  fi

  _lock_cache=""
  if [ -n "${XDG_CACHE_HOME:-}" ]; then
    _lock_cache="$(strip_trailing_slashes "$XDG_CACHE_HOME")/pobr/locks"
  elif [ -n "${HOME:-}" ]; then
    _lock_cache="$(strip_trailing_slashes "$HOME")/.cache/pobr/locks"
  fi
  if [ -n "$_lock_cache" ] && [ -d "$_lock_cache" ] && [ ! -L "$_lock_cache" ]; then
    if rm -rf "$_lock_cache" 2>/dev/null; then
      _removed=$((_removed + 1))
      rmdir "$(dirname "$_lock_cache")" 2>/dev/null || true
    fi
  fi

  printf '%s\n' "$_removed"
}

run_clean() {
  _bin_dir="$1"
  _data_dir="$2"
  _tmp_root="$3"
  _count="$(clean_leftovers "$_bin_dir" "$_data_dir" "$_tmp_root" "")"
  if [ "$_count" -gt 0 ]; then
    say "Cleaned ${_count} leftover temporary item(s)."
  else
    say "Nothing to clean."
  fi
}

run_uninstall() {
  _bin_dir="$1"
  _data_dir="$2"
  _remove_data="$3"
  _force="$4"
  _tmp_root="$5"

  _bin_target="${_bin_dir}/pobr"
  _bin_status="not installed"
  if [ -e "$_bin_target" ] || [ -L "$_bin_target" ]; then
    rm -f "$_bin_target" || die "failed to remove $_bin_target"
    _bin_status="removed (${_bin_target})"
  fi

  _data_status="kept (--no-data)"
  if [ "$_remove_data" -eq 1 ]; then
    validate_dir_path "--data-dir" "$_data_dir"
    _home_norm=""
    _home_phys=""
    if [ -n "${HOME:-}" ]; then
      _home_norm="$(strip_trailing_slashes "$HOME")"
      _home_phys="$(resolve_dir_physical "$_home_norm")"
    fi
    _xdg_norm=""
    _xdg_phys=""
    if [ -n "${XDG_DATA_HOME:-}" ]; then
      _xdg_norm="$(strip_trailing_slashes "$XDG_DATA_HOME")"
      _xdg_phys="$(resolve_dir_physical "$_xdg_norm")"
    fi
    if [ -n "$_home_norm" ] && [ "$_data_dir" = "$_home_norm" ]; then
      die "refusing to remove HOME directory: $_data_dir"
    fi
    if [ -n "$_xdg_norm" ] && [ "$_data_dir" = "$_xdg_norm" ]; then
      die "refusing to remove XDG_DATA_HOME directory: $_data_dir"
    fi
    if [ -L "$_data_dir" ]; then
      rm -f "$_data_dir" || die "failed to remove symlink $_data_dir"
      _data_status="removed symlink (${_data_dir})"
    elif [ -d "$_data_dir" ]; then
      _data_phys="$(resolve_dir_physical "$_data_dir")"
      validate_dir_path "--data-dir" "$_data_phys"
      if [ -n "$_home_phys" ] && [ "$_data_phys" = "$_home_phys" ]; then
        die "refusing to remove HOME directory: $_data_dir"
      fi
      if [ -n "$_xdg_phys" ] && [ "$_data_phys" = "$_xdg_phys" ]; then
        die "refusing to remove XDG_DATA_HOME directory: $_data_dir"
      fi
      if [ "$_force" -ne 1 ] && ! is_pobr_data_dir "$_data_dir"; then
        die "refusing to remove $_data_dir: does not look like a pobr data directory (pass --force to override)"
      fi
      rm -rf "$_data_dir" || die "failed to remove $_data_dir"
      _data_parent="$(dirname "$_data_dir")"
      if [ "$(basename "$_data_dir")" = "data" ] && [ "$(basename "$_data_parent")" = "pobr" ]; then
        rmdir "$_data_parent" 2>/dev/null || true
      fi
      _data_status="removed (${_data_dir})"
    elif [ -e "$_data_dir" ]; then
      if [ "$_force" -ne 1 ]; then
        die "refusing to remove non-directory path $_data_dir (pass --force to override)"
      fi
      rm -f "$_data_dir" || die "failed to remove $_data_dir"
      _data_status="removed (${_data_dir})"
    else
      _data_status="not installed"
    fi
  fi

  _config_file=""
  if [ -n "${XDG_CONFIG_HOME:-}" ]; then
    _config_file="$(strip_trailing_slashes "$XDG_CONFIG_HOME")/pobr/active-build"
  elif [ -n "${HOME:-}" ]; then
    _config_file="$(strip_trailing_slashes "$HOME")/.config/pobr/active-build"
  fi
  _config_status=""
  if [ -n "$_config_file" ] && { [ -e "$_config_file" ] || [ -L "$_config_file" ]; }; then
    rm -f "$_config_file" || die "failed to remove $_config_file"
    _config_dir="$(dirname "$_config_file")"
    rmdir "$_config_dir" 2>/dev/null || true
    _config_status="removed (${_config_file})"
  fi

  _cleaned="$(clean_leftovers "$_bin_dir" "$_data_dir" "$_tmp_root" "")"
  say ""
  say "Uninstalled pobr"
  say "  Binary: ${_bin_status}"
  say "  Data:   ${_data_status}"
  if [ -n "$_config_status" ]; then
    say "  Config: ${_config_status}"
  fi
  if [ "$_cleaned" -gt 0 ]; then
    say "  Temp:   cleaned ${_cleaned} leftover item(s)"
  fi
}

detect_target() {
  _os="$(uname -s 2>/dev/null || printf 'unknown')"
  _arch="$(uname -m 2>/dev/null || printf 'unknown')"
  case "$_os" in
    Linux)
      case "$_arch" in
        x86_64 | amd64)
          printf '%s\n' "x86_64-unknown-linux-musl"
          ;;
        aarch64 | arm64)
          printf '%s\n' "aarch64-unknown-linux-musl"
          ;;
        *)
          die "unsupported Linux architecture: $_arch (supported: x86_64, aarch64)"
          ;;
      esac
      ;;
    Darwin)
      case "$_arch" in
        arm64 | aarch64)
          printf '%s\n' "aarch64-apple-darwin"
          ;;
        x86_64 | amd64)
          if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || printf '0')" = "1" ]; then
            printf '%s\n' "aarch64-apple-darwin"
          else
            printf '%s\n' "x86_64-apple-darwin"
          fi
          ;;
        *)
          die "unsupported macOS architecture: $_arch (supported: arm64, x86_64)"
          ;;
      esac
      ;;
    *)
      die "unsupported operating system: $_os (supported: Linux x86_64/aarch64, macOS arm64/x86_64)"
      ;;
  esac
}

detect_downloader() {
  if command -v curl >/dev/null 2>&1; then
    printf '%s\n' "curl"
  elif command -v wget >/dev/null 2>&1; then
    printf '%s\n' "wget"
  else
    die "neither curl nor wget is installed"
  fi
}

download_file() {
  _downloader="$1"
  _url="$2"
  _dest="$3"
  case "$_downloader" in
    curl)
      curl -fsSL --proto '=https' --tlsv1.2 -o "$_dest" "$_url" \
        || die "failed to download $_url"
      ;;
    wget)
      wget -qO "$_dest" "$_url" \
        || die "failed to download $_url"
      ;;
    *)
      die "unsupported downloader: $_downloader"
      ;;
  esac
}

resolve_latest_version() {
  _downloader="$1"
  _latest_url="${REPO_URL}/releases/latest"
  _resolved_url=""
  case "$_downloader" in
    curl)
      _resolved_url="$(curl -fsSLI --proto '=https' --tlsv1.2 -o /dev/null -w '%{url_effective}' "$_latest_url")" \
        || die "failed to resolve latest release from $_latest_url"
      ;;
    wget)
      _wget_out="$(wget -S --spider "$_latest_url" 2>&1)" \
        || die "failed to resolve latest release from $_latest_url"
      _resolved_url="$(printf '%s\n' "$_wget_out" | awk '
        tolower($1) == "location:" {
          u = $2
          sub(/\r$/, "", u)
          if (u ~ /\/releases\/tag\/v/) last = u
        }
        END {
          if (last != "") print last
        }
      ')"
      ;;
  esac

  case "$_resolved_url" in
    */releases/tag/v*)
      _tag="${_resolved_url##*/releases/tag/}"
      _tag="${_tag%%[?#/]*}"
      validate_version "$_tag"
      printf '%s\n' "$_tag"
      ;;
    *)
      die "could not determine latest release tag from $_latest_url (pass --version vX.Y.Z)"
      ;;
  esac
}

resolve_from_dir_version() {
  _dir="$1"
  _target="$2"
  _matched=""
  _count=0
  for _candidate in "$_dir"/pobr-v*-"${_target}".tar.gz; do
    if [ -f "$_candidate" ]; then
      _base="$(basename "$_candidate")"
      _tag="${_base#pobr-}"
      _tag="${_tag%-"${_target}".tar.gz}"
      _matched="$_tag"
      _count=$((_count + 1))
    fi
  done
  if [ "$_count" -eq 0 ]; then
    die "no pobr-v*-${_target}.tar.gz archive found in $_dir"
  fi
  if [ "$_count" -gt 1 ]; then
    die "multiple pobr-v*-${_target}.tar.gz archives found in $_dir; pass --version <vX.Y.Z>"
  fi
  validate_version "$_matched"
  printf '%s\n' "$_matched"
}

sha256_file() {
  _file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    _raw="$(sha256sum "$_file")" || die "failed to compute SHA-256 for $_file"
  elif command -v shasum >/dev/null 2>&1; then
    _raw="$(shasum -a 256 "$_file")" || die "failed to compute SHA-256 for $_file"
  else
    die "neither sha256sum nor shasum is installed"
  fi
  _sum="$(printf '%s\n' "$_raw" | awk '{ print tolower($1) }')"
  case "$_sum" in
    *[!0-9a-f]*) die "invalid SHA-256 digest computed for $_file" ;;
  esac
  if [ "${#_sum}" -ne 64 ]; then
    die "failed to compute SHA-256 for $_file"
  fi
  printf '%s\n' "$_sum"
}

verify_checksum() {
  _sums_file="$1"
  _asset_name="$2"
  _asset_path="$3"

  [ -f "$_sums_file" ] || die "missing checksum file: $_sums_file"
  [ -f "$_asset_path" ] || die "missing archive: $_asset_path"

  _expected="$(awk -v target="$_asset_name" '
    {
      sub(/\r$/, "")
      if (NF != 2) next
      sum = tolower($1)
      name = $2
      sub(/^\*/, "", name)
      sub(/^\.\//, "", name)
      if (name == target) {
        count++
        found = sum
      }
    }
    END {
      if (count == 1 && length(found) == 64 && found ~ /^[0-9a-f]+$/) {
        print found
      } else if (count > 1) {
        print "DUPLICATE"
      }
    }
  ' "$_sums_file")"

  if [ -z "$_expected" ]; then
    die "checksum entry missing for $_asset_name in SHA256SUMS"
  fi
  if [ "$_expected" = "DUPLICATE" ]; then
    die "duplicate checksum entries for $_asset_name in SHA256SUMS"
  fi

  _actual="$(sha256_file "$_asset_path")"
  if [ "$_actual" != "$_expected" ]; then
    die "SHA-256 mismatch for $_asset_name (expected $_expected, got $_actual)"
  fi
}

check_tar_paths() {
  _archive="$1"
  _entries="$(tar -tzf "$_archive")" || die "failed to read archive $_archive"
  printf '%s\n' "$_entries" | awk '
    /^\// { exit 1 }
    /(^|\/)\.\.(\/|$)/ { exit 1 }
  ' || die "refusing to extract unsafe path from $_archive"
  _listing="$(tar -tvzf "$_archive")" || die "failed to inspect archive $_archive"
  printf '%s\n' "$_listing" | awk '
    /^[[:space:]]*$/ { next }
    !/^[-d]/ { exit 1 }
    / link to / { exit 1 }
  ' || die "refusing to extract symlink, hardlink, or special file from $_archive"
}

main() {
  trap 'cleanup' EXIT
  trap 'cleanup; exit 129' HUP
  trap 'cleanup; exit 130' INT
  trap 'cleanup; exit 143' TERM

  MODE="install"
  MODE_SET=0
  FORCE=0
  VERSION="${POBR_VERSION:-}"
  VERSION_FLAG_SET=0
  BIN_DIR="${POBR_INSTALL_DIR:-}"
  BIN_DIR_EXPLICIT=0
  if [ -n "$BIN_DIR" ]; then
    BIN_DIR_EXPLICIT=1
  fi
  DATA_DIR="${POBR_DATA_DIR:-}"
  INSTALL_DATA=1
  FROM_DIR=""

  while [ "$#" -gt 0 ]; do
    case "$1" in
      --upgrade)
        if [ "$MODE_SET" -eq 1 ] && [ "$MODE" != "upgrade" ]; then
          printf 'error: cannot combine --upgrade with --%s\n' "$MODE" >&2
          exit 2
        fi
        MODE="upgrade"
        MODE_SET=1
        shift
        ;;
      --clean)
        if [ "$MODE_SET" -eq 1 ] && [ "$MODE" != "clean" ]; then
          printf 'error: cannot combine --clean with --%s\n' "$MODE" >&2
          exit 2
        fi
        MODE="clean"
        MODE_SET=1
        shift
        ;;
      --uninstall)
        if [ "$MODE_SET" -eq 1 ] && [ "$MODE" != "uninstall" ]; then
          printf 'error: cannot combine --uninstall with --%s\n' "$MODE" >&2
          exit 2
        fi
        MODE="uninstall"
        MODE_SET=1
        shift
        ;;
      --force)
        FORCE=1
        shift
        ;;
      --version)
        [ "$#" -ge 2 ] || { printf 'error: --version requires a value\n' >&2; exit 2; }
        VERSION="$2"
        VERSION_FLAG_SET=1
        shift 2
        ;;
      --version=*)
        VERSION="${1#--version=}"
        VERSION_FLAG_SET=1
        shift
        ;;
      --bin-dir)
        [ "$#" -ge 2 ] || { printf 'error: --bin-dir requires a value\n' >&2; exit 2; }
        BIN_DIR="$2"
        BIN_DIR_EXPLICIT=1
        shift 2
        ;;
      --bin-dir=*)
        BIN_DIR="${1#--bin-dir=}"
        BIN_DIR_EXPLICIT=1
        shift
        ;;
      --data-dir)
        [ "$#" -ge 2 ] || { printf 'error: --data-dir requires a value\n' >&2; exit 2; }
        DATA_DIR="$2"
        shift 2
        ;;
      --data-dir=*)
        DATA_DIR="${1#--data-dir=}"
        shift
        ;;
      --no-data)
        INSTALL_DATA=0
        shift
        ;;
      --from-dir)
        [ "$#" -ge 2 ] || { printf 'error: --from-dir requires a value\n' >&2; exit 2; }
        FROM_DIR="$2"
        shift 2
        ;;
      --from-dir=*)
        FROM_DIR="${1#--from-dir=}"
        shift
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *)
        printf 'error: unknown option: %s\n' "$1" >&2
        printf 'Run with --help for usage.\n' >&2
        exit 2
        ;;
    esac
  done

  if [ "$MODE" = "clean" ] || [ "$MODE" = "uninstall" ]; then
    if [ "$VERSION_FLAG_SET" -eq 1 ]; then
      printf 'error: --version cannot be used with --%s\n' "$MODE" >&2
      exit 2
    fi
    if [ -n "$FROM_DIR" ]; then
      printf 'error: --from-dir cannot be used with --%s\n' "$MODE" >&2
      exit 2
    fi
  fi

  if [ -z "$BIN_DIR" ]; then
    [ -n "${HOME:-}" ] || die "HOME is not set; pass --bin-dir <dir> or set POBR_INSTALL_DIR"
    BIN_DIR="${HOME}/.local/bin"
  fi
  BIN_DIR="$(strip_trailing_slashes "$BIN_DIR")"
  validate_dir_path "--bin-dir" "$BIN_DIR"

  if [ -z "$DATA_DIR" ]; then
    if [ -n "${XDG_DATA_HOME:-}" ]; then
      DATA_DIR="${XDG_DATA_HOME}/pobr/data"
    elif [ -n "${HOME:-}" ]; then
      DATA_DIR="${HOME}/.local/share/pobr/data"
    elif [ "$INSTALL_DATA" -eq 1 ] && [ "$MODE" != "clean" ]; then
      die "HOME is not set; pass --data-dir <dir> or set POBR_DATA_DIR"
    fi
  fi
  if [ -n "$DATA_DIR" ]; then
    DATA_DIR="$(strip_trailing_slashes "$DATA_DIR")"
    if [ "$INSTALL_DATA" -eq 1 ] || [ "$MODE" = "clean" ]; then
      validate_dir_path "--data-dir" "$DATA_DIR"
    fi
  fi

  TMP_ROOT="$(strip_trailing_slashes "${TMPDIR:-/tmp}")"

  if [ "$MODE" = "clean" ]; then
    run_clean "$BIN_DIR" "$DATA_DIR" "$TMP_ROOT"
    exit 0
  fi

  if [ "$MODE" = "uninstall" ]; then
    run_uninstall "$BIN_DIR" "$DATA_DIR" "$INSTALL_DATA" "$FORCE" "$TMP_ROOT"
    exit 0
  fi

  command -v tar >/dev/null 2>&1 || die "tar is required"
  command -v awk >/dev/null 2>&1 || die "awk is required"
  if ! command -v sha256sum >/dev/null 2>&1 && ! command -v shasum >/dev/null 2>&1; then
    die "neither sha256sum nor shasum is installed"
  fi

  EXISTING_BIN="${BIN_DIR}/pobr"
  INSTALLED_VERSION=""
  if [ "$MODE" = "upgrade" ]; then
    if [ ! -e "$EXISTING_BIN" ] && [ ! -L "$EXISTING_BIN" ]; then
      _path_bin=""
      if [ "$BIN_DIR_EXPLICIT" -eq 0 ]; then
        _path_bin="$(command -v pobr 2>/dev/null || true)"
      fi
      if [ -n "$_path_bin" ]; then
        die "pobr is not installed at ${EXISTING_BIN} (found ${_path_bin} on PATH; pass --bin-dir $(dirname "$_path_bin"))"
      fi
      die "pobr is not installed at ${EXISTING_BIN} (run without --upgrade to install)"
    fi
    INSTALLED_VERSION="$(detect_installed_version "$EXISTING_BIN" || true)"
  fi

  TARGET="$(detect_target)"

  if [ -n "$VERSION" ]; then
    case "$VERSION" in
      [0-9]*) VERSION="v${VERSION}" ;;
    esac
    validate_version "$VERSION"
  fi

  DOWNLOADER=""
  if [ -n "$FROM_DIR" ]; then
    [ -d "$FROM_DIR" ] || die "local directory does not exist: $FROM_DIR"
    FROM_DIR="$(strip_trailing_slashes "$FROM_DIR")"
    if [ -z "$VERSION" ]; then
      VERSION="$(resolve_from_dir_version "$FROM_DIR" "$TARGET")"
    fi
  else
    DOWNLOADER="$(detect_downloader)"
    if [ -z "$VERSION" ]; then
      VERSION="$(resolve_latest_version "$DOWNLOADER")"
    fi
  fi

  if [ "$MODE" = "upgrade" ] && [ "$FORCE" -ne 1 ] && [ -n "$INSTALLED_VERSION" ] && [ "$INSTALLED_VERSION" = "$VERSION" ]; then
    _up_to_date=0
    if [ "$INSTALL_DATA" -eq 0 ]; then
      if "$EXISTING_BIN" --skill >/dev/null 2>&1; then
        _up_to_date=1
      fi
    else
      _data_release="$(read_data_release "$DATA_DIR")"
      if [ -n "$_data_release" ] && [ "$_data_release" = "$VERSION" ] \
        && "$EXISTING_BIN" --data-dir "$DATA_DIR" data verify >/dev/null 2>&1; then
        _up_to_date=1
      fi
    fi
    if [ "$_up_to_date" -eq 1 ]; then
      say "pobr ${VERSION} is already up to date (${EXISTING_BIN})"
      if [ "$INSTALL_DATA" -eq 1 ]; then
        say "  Data: ${DATA_DIR} (verified)"
      fi
      exit 0
    fi
  fi

  TMP_DIR="$(mktemp -d "${TMP_ROOT}/pobr-install.XXXXXX")"

  BIN_ASSET="pobr-${VERSION}-${TARGET}.tar.gz"
  DATA_ASSET="pobr-data-${VERSION}.tar.gz"
  if [ -n "$FROM_DIR" ]; then
    SUMS_PATH="${FROM_DIR}/SHA256SUMS"
    BIN_ARCHIVE="${FROM_DIR}/${BIN_ASSET}"
    DATA_ARCHIVE="${FROM_DIR}/${DATA_ASSET}"
    [ -f "$SUMS_PATH" ] || die "missing ${SUMS_PATH}"
    [ -f "$BIN_ARCHIVE" ] || die "missing ${BIN_ARCHIVE}"
    if [ "$INSTALL_DATA" -eq 1 ]; then
      [ -f "$DATA_ARCHIVE" ] || die "missing ${DATA_ARCHIVE}"
    fi
  else
    RELEASE_BASE="${REPO_URL}/releases/download/${VERSION}"
    SUMS_PATH="${TMP_DIR}/SHA256SUMS"
    BIN_ARCHIVE="${TMP_DIR}/${BIN_ASSET}"
    DATA_ARCHIVE="${TMP_DIR}/${DATA_ASSET}"

    if [ "$MODE" = "upgrade" ]; then
      say "Upgrading pobr ${INSTALLED_VERSION:-unknown} -> ${VERSION} (${TARGET})..."
    else
      say "Downloading pobr ${VERSION} (${TARGET})..."
    fi
    download_file "$DOWNLOADER" "${RELEASE_BASE}/SHA256SUMS" "$SUMS_PATH"
    download_file "$DOWNLOADER" "${RELEASE_BASE}/${BIN_ASSET}" "$BIN_ARCHIVE"
    if [ "$INSTALL_DATA" -eq 1 ]; then
      download_file "$DOWNLOADER" "${RELEASE_BASE}/${DATA_ASSET}" "$DATA_ARCHIVE"
    fi
  fi

  # Verify checksums for all required archives before touching target directories.
  verify_checksum "$SUMS_PATH" "$BIN_ASSET" "$BIN_ARCHIVE"
  if [ "$INSTALL_DATA" -eq 1 ]; then
    verify_checksum "$SUMS_PATH" "$DATA_ASSET" "$DATA_ARCHIVE"
  fi

  # Extract and validate the binary archive in temporary staging first.
  check_tar_paths "$BIN_ARCHIVE"
  mkdir -p "${TMP_DIR}/bin-extract"
  tar -xzf "$BIN_ARCHIVE" -C "${TMP_DIR}/bin-extract" || die "failed to extract $BIN_ASSET"

  EXTRACTED_BIN=""
  if [ -f "${TMP_DIR}/bin-extract/pobr" ] && [ ! -L "${TMP_DIR}/bin-extract/pobr" ]; then
    EXTRACTED_BIN="${TMP_DIR}/bin-extract/pobr"
  elif [ -f "${TMP_DIR}/bin-extract/pobr-${VERSION}-${TARGET}/pobr" ] && [ ! -L "${TMP_DIR}/bin-extract/pobr-${VERSION}-${TARGET}/pobr" ]; then
    EXTRACTED_BIN="${TMP_DIR}/bin-extract/pobr-${VERSION}-${TARGET}/pobr"
  else
    die "archive $BIN_ASSET does not contain a regular pobr executable"
  fi

  # Stage and validate game data on the target filesystem before modifying existing data or binary.
  INSTALLED_PATCH=""
  if [ "$INSTALL_DATA" -eq 1 ]; then
    check_tar_paths "$DATA_ARCHIVE"
    DATA_PARENT="$(dirname "$DATA_DIR")"
    mkdir -p "$DATA_PARENT"
    DATA_STAGE="$(mktemp -d "${DATA_PARENT}/.pobr-data.stage.XXXXXX")"
    tar -xzf "$DATA_ARCHIVE" -C "$DATA_STAGE" || die "failed to extract $DATA_ASSET"

    if [ ! -f "${DATA_STAGE}/CURRENT" ] || [ -L "${DATA_STAGE}/CURRENT" ]; then
      die "archive $DATA_ASSET is missing CURRENT"
    fi
    INSTALLED_PATCH="$(awk 'NR == 1 { sub(/\r$/, ""); gsub(/^[ \t]+|[ \t]+$/, ""); print; exit }' "${DATA_STAGE}/CURRENT")"
    validate_patch "$INSTALLED_PATCH"
    if [ ! -f "${DATA_STAGE}/${INSTALLED_PATCH}/manifest.json" ] || [ -L "${DATA_STAGE}/${INSTALLED_PATCH}/manifest.json" ]; then
      die "archive $DATA_ASSET is missing ${INSTALLED_PATCH}/manifest.json"
    fi
    if [ ! -d "${DATA_STAGE}/overlay-common" ] || [ -L "${DATA_STAGE}/overlay-common" ]; then
      die "archive $DATA_ASSET is missing overlay-common/"
    fi
    printf '%s\n' "$VERSION" > "${DATA_STAGE}/.pobr-release"
    chmod 0755 "$DATA_STAGE"
  fi

  # Atomically install the binary in BIN_DIR, keeping a backup until verification succeeds.
  mkdir -p "$BIN_DIR"
  BIN_TARGET="${BIN_DIR}/pobr"
  if [ -e "$BIN_TARGET" ] || [ -L "$BIN_TARGET" ]; then
    BIN_BACKUP_TMP="$(mktemp "${BIN_DIR}/.pobr.bak.XXXXXX")"
    rm -f "$BIN_BACKUP_TMP"
    cp -pP "$BIN_TARGET" "$BIN_BACKUP_TMP"
    BIN_BACKUP="$BIN_BACKUP_TMP"
    BIN_BACKUP_TMP=""
  fi
  BIN_TMP="$(mktemp "${BIN_DIR}/.pobr.tmp.XXXXXX")"
  cp "$EXTRACTED_BIN" "$BIN_TMP"
  chmod 0755 "$BIN_TMP"
  if mv -f "$BIN_TMP" "$BIN_TARGET"; then
    BIN_TMP=""
    BIN_INSTALLED=1
  else
    die "failed to install pobr binary into $BIN_TARGET"
  fi

  # Atomically swap staged game data into DATA_DIR, keeping backup until verification succeeds.
  if [ "$INSTALL_DATA" -eq 1 ]; then
    DATA_TARGET="$DATA_DIR"
    if [ -e "$DATA_DIR" ] || [ -L "$DATA_DIR" ]; then
      DATA_BACKUP_DIR="$(mktemp -d "${DATA_PARENT}/.pobr-data.bak.XXXXXX")"
      mv "$DATA_DIR" "${DATA_BACKUP_DIR}/prev"
    fi
    if mv "$DATA_STAGE" "$DATA_DIR"; then
      DATA_STAGE=""
      DATA_INSTALLED=1
    else
      die "failed to install game data into $DATA_DIR"
    fi
  fi

  # Smoke-check the installed binary (and game data when installed) before discarding backups.
  if [ "$INSTALL_DATA" -eq 1 ]; then
    "$BIN_TARGET" --data-dir "$DATA_DIR" data verify >/dev/null \
      || die "pobr data verify failed for installed data at $DATA_DIR"
  else
    "$BIN_TARGET" --skill >/dev/null \
      || die "installed pobr binary failed smoke check (--skill)"
  fi

  # Verification succeeded: commit by discarding backups and cleaning stale artifacts.
  DATA_INSTALLED=0
  if [ -n "$DATA_BACKUP_DIR" ]; then
    rm -rf "$DATA_BACKUP_DIR"
    DATA_BACKUP_DIR=""
  fi
  DATA_TARGET=""
  BIN_INSTALLED=0
  if [ -n "$BIN_BACKUP" ]; then
    rm -f "$BIN_BACKUP"
    BIN_BACKUP=""
  fi
  BIN_TARGET=""

  say ""
  if [ "$MODE" = "upgrade" ]; then
    say "Upgraded pobr ${INSTALLED_VERSION:-unknown} -> ${VERSION} (${TARGET})"
  else
    say "Installed pobr ${VERSION} (${TARGET})"
  fi
  say "  Binary: ${BIN_DIR}/pobr"
  if [ "$INSTALL_DATA" -eq 1 ]; then
    say "  Data:   ${DATA_DIR} (patch ${INSTALLED_PATCH}, verified)"
  else
    say "  Data:   skipped (--no-data)"
  fi
  say ""
  say "Next steps:"
  say "  pobr --skill          # Print the built-in CLI guide"
  if [ "$INSTALL_DATA" -eq 1 ]; then
    say "  pobr data info        # Show installed game data details"
  fi

  case ":${PATH:-}:" in
    *":${BIN_DIR}:"*) ;;
    *)
      say ""
      say "Note: ${BIN_DIR} is not in your PATH."
      say "Add it to your shell profile:"
      say "  export PATH=\"${BIN_DIR}:\$PATH\""
      ;;
  esac
}

main "$@"
