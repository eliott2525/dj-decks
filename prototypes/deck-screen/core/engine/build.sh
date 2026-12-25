#!/usr/bin/env bash
# Compiles the engine for the browser, into ../deck.wasm. Needs the Rust target wasm32-unknown-unknown.
# With WASM_STD set to a folder that holds that target's library, the installed Rust stays untouched.
set -euo pipefail
cd "$(dirname "$0")"
# The file is public: it says no more about this computer than the names inside the project.
root="$(cd ../../../.. && pwd)"
flags="-C target-feature=+simd128 --remap-path-prefix=$root=dj-decks --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
if [[ -n "${WASM_STD:-}" ]]; then flags="$flags --sysroot $WASM_STD"; fi
RUSTFLAGS="$flags" cargo build --release --target wasm32-unknown-unknown --target-dir "${TARGET_DIR:-target}"
cp "${TARGET_DIR:-target}/wasm32-unknown-unknown/release/deck_screen_engine.wasm" ../deck.wasm
ls -l ../deck.wasm
