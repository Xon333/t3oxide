#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
case "$*" in
  ""|--format-only) ;;
  *) printf 'Usage: %s [--format-only]\n' "$0" >&2; exit 2 ;;
esac
cargo fmt --all --check
cargo fmt --manifest-path vendor/superlighttui/Cargo.toml --check
if [[ ${1:-} == --format-only ]]; then exit 0; fi
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo clippy --locked -p superlighttui --lib -- -D warnings
cargo test --locked --all-targets
RUSTDOCFLAGS="${RUSTDOCFLAGS:+$RUSTDOCFLAGS }-D warnings" cargo doc --locked --no-deps
