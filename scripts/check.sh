#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
case "$*" in
  ""|--syntax-only) ;;
  *) printf 'Usage: %s [--syntax-only]\n' "$0" >&2; exit 2 ;;
esac
for file in adapter/*.mjs scripts/*.mjs tests/*.mjs; do node --check "$file"; done
for file in scripts/*.sh .githooks/pre-commit; do bash -n "$file"; done
python3 -m py_compile scripts/*.py tests/*.py
if [[ ${1:-} == --syntax-only ]]; then exit 0; fi
python3 scripts/check-docs.py
node --test --test-concurrency=1 --test-reporter=tap tests/*.test.mjs
python3 -m unittest discover -s tests -p test_measure.py
