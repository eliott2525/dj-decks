#!/bin/bash
# Runs the tests of several parts beside each other, and shows them one after the other: tests/page/beside.sh songs decks
# `1/3` stands for the first third of all files here, so that a new file is never forgotten.
set -uo pipefail
cd "$(dirname "$0")/../.."
if [[ ${1:-} =~ ^([0-9]+)/([0-9]+)$ ]]; then
    all=(tests/page/*.py) && all=("${all[@]##*/}") && all=("${all[@]%.py}") && set --
    n=0
    for part in "${all[@]}"; do
        [[ $part == hand ]] && continue
        ((n++ % BASH_REMATCH[2] == BASH_REMATCH[1] - 1)) && set -- "$@" "$part"
    done
fi
said=$(mktemp -d)
try() { python3 -B -u "tests/page/$1.py" > "$said/$1" 2>&1; echo $? > "$said/$1.code"; }
# The waveforms measure how evenly the pictures come. Beside others, a machine without a graphics card draws 38 in a second
# instead of 60, and that says nothing about the page. So they come after the others, alone.
for part in "$@"; do [[ $part == waveforms ]] || try "$part" & done
wait
for part in "$@"; do [[ $part != waveforms ]] || try "$part"; done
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
