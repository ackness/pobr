#!/usr/bin/env bash
# Run inside the Wrangler action. Never log the full Pages configuration.
set -euo pipefail

project="https://api.cloudflare.com/client/v4/accounts/$CLOUDFLARE_ACCOUNT_ID/pages/projects/pobr-web"
active=$(curl -fsS --max-time 30 -H "Authorization: Bearer $CLOUDFLARE_API_TOKEN" "$project" |
  jq -er 'select(.success) | .result
    | select(.production_branch == "master" and (.domains | index("pobr.win")))
    | .canonical_deployment | select(.environment == "production" and (.id | length > 0))
    | [.id, .deployment_trigger.metadata.commit_hash] | @tsv')
case "${1:-}" in
  before)
    python3 -I scripts/release.py deploy
    printf 'Previous pobr.win deployment: %s\n' "$active" | tee -a "$GITHUB_STEP_SUMMARY"
    ;;
  after)
    [[ "${active#*$'\t'}" == "$GITHUB_SHA" ]] || { echo "Unexpected production revision" >&2; exit 1; }
    printf 'Active pobr.win deployment: %s\n' "$active" | tee -a "$GITHUB_STEP_SUMMARY"
    ;;
  *) exit 2 ;;
esac
