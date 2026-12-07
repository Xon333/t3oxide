#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

mode=verify
if [[ ${1:-} == --benchmark ]]; then
  mode=benchmark
  shift
elif [[ ${1:-} == --idle ]]; then
  mode=idle
  shift
fi
case "$#" in
  0)
    target=${CARGO_TARGET_DIR:-target}
    cargo build --locked --release --target-dir "$target" --bin t3oxide
    binary="$target/release/t3oxide"
    ;;
  2)
    [[ $1 == --binary ]] || { printf 'Expected --binary FILE\n' >&2; exit 2; }
    binary=$2
    ;;
  *)
    printf 'Usage: %s [--idle] [--binary FILE]\n' "$0" >&2
    exit 2
    ;;
esac

unset PYTHONOPTIMIZE
exec uv run --no-project --python 3.13 --with-requirements tests/requirements-e2e.txt \
  python -B tests/e2e.py "$mode" "$binary"
