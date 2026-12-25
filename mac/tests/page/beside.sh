#!/bin/bash
# Runs the tests of several parts beside each other, and shows them one after the other: tests/page/beside.sh songs decks
set -uo pipefail
cd "$(dirname "$0")/../.."
said=$(mktemp -d)
for part in "$@"; do
    (python3 -B -u "tests/page/$part.py" > "$said/$part" 2>&1; echo $? > "$said/$part.code") &
done
wait
failed=()
for part in "$@"; do
    echo "== $part"
    cat "$said/$part"
    [[ $(cat "$said/$part.code") == 0 ]] || failed+=("$part")
done
if ((${#failed[@]})); then
    echo "::error title=The new window::Failed: ${failed[*]}"
    exit 1
fi
