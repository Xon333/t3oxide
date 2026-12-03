#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
OUTPUT=${T3OXIDE_OUTPUT:-dist/t3oxide}
TARGET_DIR=${CARGO_TARGET_DIR:-target}
cargo build --release --locked --target-dir "$TARGET_DIR" --bin t3oxide
mkdir -p "$(dirname "$OUTPUT")"
# Publish a fresh inode so macOS validates the new executable's code signature.
staged=$(mktemp "${OUTPUT}.XXXXXXXX")
trap 'rm -f -- "$staged"' EXIT
cp "$TARGET_DIR/release/t3oxide" "$staged"
chmod 755 "$staged"
mv -f "$staged" "$OUTPUT"
mkdir -p dist
cp NOTICE dist/NOTICE
cp -R LICENSES dist/
"$OUTPUT" --version
printf 'Built %s (no installation performed)\n' "$OUTPUT"
