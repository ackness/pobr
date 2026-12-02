#!/usr/bin/env bash
# Compatibility forwarder: the development commands live in devtools/dev.py and
# are normally reached through `mise run <task>` or `python3 -m devtools dev`.
# Kept because pipeline/runtime and pipeline/diagnostics scripts (not yet migrated)
# invoke this exact path for `versions`, `snapshot:report` and `reference commit`.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CALLER_PWD="$PWD"
cd "$ROOT"
exec python3 -m devtools --caller "$CALLER_PWD" dev "$@"
