#!/usr/bin/env bash
# Regenerates all blind-test FLAC clips and clips.json in chapters/02-the-sound-engine/key-lock/
# from the current key-lock engines in one command.
# Usage:
#   ./engine/compare/make_key_lock_clips.sh [--mixxx-dir DIR] [--target-lufs -18.0]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WORK_DIR="$ROOT/engine/target/key-lock-clips"
OUT_DIR="$ROOT/chapters/02-the-sound-engine/key-lock"
MIXXX_DIR=""
TARGET_LUFS="-18.0"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --mixxx-dir) MIXXX_DIR="$2"; shift 2 ;;
    --target-lufs) TARGET_LUFS="$2"; shift 2 ;;
    --work-dir) WORK_DIR="$2"; shift 2 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

RUST_ARGS=(--out "$WORK_DIR")
if [[ -n "$MIXXX_DIR" ]]; then
  RUST_ARGS+=(--mixxx-dir "$MIXXX_DIR")
fi

BUILD_CMD=(cargo run --release -p deck-bench --example key_lock_clips -- "${RUST_ARGS[@]}")
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-8}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/key-lock-clips-build}"

if command -v attguard >/dev/null 2>&1; then
  (cd "$ROOT/engine" && attguard run build -- "${BUILD_CMD[@]}")
else
  (cd "$ROOT/engine" && "${BUILD_CMD[@]}")
fi

python3 "$ROOT/engine/compare/pack_key_lock_clips.py" \
  --work-dir "$WORK_DIR" \
  --out-dir "$OUT_DIR" \
  --target-lufs "$TARGET_LUFS"
