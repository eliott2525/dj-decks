#!/usr/bin/env bash
# Builds the page into mixer/listen/dist, or into the folder that you name:
#   mixer/listen/build.sh [FOLDER]
# Needs the Rust target wasm32-unknown-unknown. With WASM_STD set to a folder that holds that target's library, the
# installed Rust stays untouched. The page needs https or localhost, because browsers want that for sound code.
set -euo pipefail
cd "$(dirname "$0")"
out="${1:-dist}"
# The page is public: it says no more about this computer than the names inside the project.
root="$(cd ../.. && pwd)"
flags="-C target-feature=+simd128 --remap-path-prefix=$root=dj-decks --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
if [[ -n "${WASM_STD:-}" ]]; then flags="$flags --sysroot $WASM_STD"; fi
target="${CARGO_TARGET_DIR:-engine/target}"
RUSTFLAGS="$flags" cargo build --locked --release --manifest-path engine/Cargo.toml --target wasm32-unknown-unknown --target-dir "$target"
mkdir -p "$out"
cp "$target/wasm32-unknown-unknown/release/mixer_listen.wasm" "$out/mixer.wasm"
cp index.html page.css page.js controls.js words.js worklet.js "$out/"
ls -l "$out"
