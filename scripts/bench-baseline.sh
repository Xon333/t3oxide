#!/usr/bin/env bash
set -euo pipefail
exec "$(dirname "$0")/verify-e2e.sh" --benchmark "$@"
