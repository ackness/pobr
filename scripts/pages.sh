#!/usr/bin/env bash
# Run inside the Wrangler action. Never log the full Pages configuration.
set -euo pipefail

api_base="${POBR_CF_API_BASE:-https://api.cloudflare.com}"
project="$api_base/client/v4/accounts/$CLOUDFLARE_ACCOUNT_ID/pages/projects/pobr-web"
public_base="${POBR_PUBLIC_BASE_URL:-https://pobr.win}"
timeout_secs="${POBR_DEPLOY_TIMEOUT_SECS:-75}"
poll_secs="${POBR_DEPLOY_POLL_SECS:-5}"

# Exit status 2 signals a non-retryable access/rate-limit/challenge block.
check_blocked() {
  local label="$1" code="$2" hdr="$3"
  if [[ "$code" == "403" || "$code" == "429" ]] || grep -Eiq '^cf-mitigated:' "$hdr"; then
    echo "$label blocked (HTTP ${code:-unknown})" >&2
    return 2
  fi
  return 0
}

query_active() {
  local max_t="$1" out="$2" hdr="$3" code curl_rc=0
  : > "$hdr"
  code=$(curl -sS --max-time "$max_t" -D "$hdr" -o "$out" -w '%{http_code}' \
    -H "Authorization: Bearer $CLOUDFLARE_API_TOKEN" "$project") || curl_rc=$?
  check_blocked "Cloudflare Pages API" "$code" "$hdr" || return $?
  (( curl_rc == 0 )) && [[ "$code" == "200" ]] || return 1
  jq -er 'select(.success) | .result
    | select(.production_branch == "master" and (.domains | index("pobr.win")))
    | .canonical_deployment | select(.environment == "production" and (.id | length > 0))
    | [.id, .deployment_trigger.metadata.commit_hash] | @tsv' "$out"
}

# Unauthenticated public probe: never send Cloudflare credentials; stop immediately on 403/429/challenge.
probe_public() {
  local url="$1" max_t="$2" out="$3" hdr="$4" code curl_rc=0
  : > "$hdr"
  code=$(curl -sS --max-time "$max_t" -D "$hdr" -o "$out" -w '%{http_code}' "$url") || curl_rc=$?
  check_blocked "Public probe $url" "$code" "$hdr" || return $?
  (( curl_rc == 0 )) && [[ "$code" == "200" ]]
}

tmp_api=$(mktemp)
tmp_ver=$(mktemp)
tmp_cli=$(mktemp)
tmp_hdr=$(mktemp)
trap 'rm -f "$tmp_api" "$tmp_ver" "$tmp_cli" "$tmp_hdr"' EXIT

case "${1:-}" in
  before)
    python3 -I scripts/release.py deploy
    active=$(query_active 15 "$tmp_api" "$tmp_hdr")
    printf 'Previous pobr.win deployment: %s\n' "$active" | tee -a "$GITHUB_STEP_SUMMARY"
    ;;
  after)
    deadline=$((SECONDS + timeout_secs))
    last_active=""
    while true; do
      rem=$((deadline - SECONDS))
      (( rem > 0 )) || break
      req_t=$((rem < 15 ? rem : 15))
      rc=0
      active=$(query_active "$req_t" "$tmp_api" "$tmp_hdr") || rc=$?
      if (( rc == 2 )); then exit 1; fi
      if (( rc == 0 )) && [[ -n "$active" ]]; then
        last_active="$active"
        if [[ "${active#*$'\t'}" == "$GITHUB_SHA" ]]; then
          rem=$((deadline - SECONDS))
          (( rem > 0 )) || break
          req_t=$((rem < 15 ? rem : 15))
          rc=0
          probe_public "$public_base/version.json" "$req_t" "$tmp_ver" "$tmp_hdr" || rc=$?
          if (( rc == 2 )); then exit 1; fi
          if (( rc == 0 )) && jq -e --arg sha "$GITHUB_SHA" '.revision == $sha' "$tmp_ver" >/dev/null 2>&1; then
            rem=$((deadline - SECONDS))
            (( rem > 0 )) || break
            req_t=$((rem < 15 ? rem : 15))
            rc=0
            probe_public "$public_base/install-cli.sh" "$req_t" "$tmp_cli" "$tmp_hdr" || rc=$?
            if (( rc == 2 )); then exit 1; fi
            if (( rc == 0 )) && test -s "$tmp_cli"; then
              printf 'Active pobr.win deployment: %s\n' "$active" | tee -a "$GITHUB_STEP_SUMMARY"
              exit 0
            fi
          fi
        fi
      fi
      rem=$((deadline - SECONDS))
      (( rem > 0 )) || break
      wait_s=$((rem < poll_secs ? rem : poll_secs))
      sleep "$wait_s"
    done
    echo "Production revision did not converge to $GITHUB_SHA within ${timeout_secs}s (last API state: ${last_active:-none})" >&2
    exit 1
    ;;
  *) exit 2 ;;
esac
