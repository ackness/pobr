#!/usr/bin/env bash
# Compatibility entry: the development commands live in devtools/dev.py.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
CALLER_PWD="$PWD"
cd "$ROOT"
exec python3 -m devtools --caller "$CALLER_PWD" dev "$@"
