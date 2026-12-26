#!/bin/bash
# Two decks in the real app on a real Mac, for the throwaway Macs of GitHub: both play, a mouse opens a volume, turns the
# Low and the filter, and puts a deck into the headphones. GitHub's Mac loses blocks of sound in every program, so two small
# programs play silence beside the app, and it may not lose more than they do. gaps.py holds the rule. It comes after
# window_on_a_mac.sh, which leaves its songs.
#   mix_on_a_mac.sh DECKS.app PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
to=$2 missed=0
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(uname -s) != Darwin ]]; then
    echo "Only for a throwaway Mac of GitHub. This would take over the screen, the mouse and the sound of the computer."
    exit 1
fi
export TMPDIR=${TMPDIR:-/tmp}
work=$(mktemp -d "$TMPDIR/mix.XXXXXX") && mkdir -p "$to"
library="$HOME/Library/Application Support/dj-decks/library.sqlite"
# macOS gives a program one signature for all of its files, so the app with one more file gets a new one.
cp -R "$1" "$work/Decks.app" && app=$work/Decks.app
cp "$here/tests/mix_on_a_mac.js" "$app/Contents/Resources/ui/report.js"
sed -i '' 's|<script src="start.js">|<script src="report.js"></script>&|' "$app/Contents/Resources/ui/index.html"
grep -q report.js "$app/Contents/Resources/ui/index.html" || exit 1
codesign --force --sign - "$app"
swiftc -o "$work/hand" "$here/tests/hand.swift" || exit 1
xcrun clang -O2 -Wall -Wextra -Werror -framework CoreAudio -o "$work/control" "$here/tests/control.c" || exit 1
hand() { "$work/hand" "$@"; }

result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=Two decks on a Mac::$1: $2"
        missed=1
    fi
}
alive() { pgrep -x Decks > /dev/null; }
end() {
    screencapture -x "$to/mix-end.png"
    [[ -n $(find ~/Library/Logs/DiagnosticReports -iname 'Decks*' -newer "$work/hand" 2> /dev/null) ]] && result "it never crashed" NO
    pkill -f "^$app/Contents/MacOS/Decks"
    pkill -f "^$work/control"
    exit $missed
}

# What the page said last. It reads a copy, so the app never has to wait for this.
said() {
    cp "$library" "$work/copy.sqlite" 2> /dev/null &&
        sqlite3 "$work/copy.sqlite" "SELECT name FROM own_lists WHERE gone = 0 AND name LIKE '$1 %=%'" 2> /dev/null | tail -n 1
}
# The value of one word in such a line.
of() { grep -oE "(^| )$1=[^ ]*" <<< "$2" | cut -d= -f2; }
holds() { [[ $(python3 -c "print(bool($1))" 2> /dev/null) == True ]]; }
place() { of "$1" "$places" | tr ',' ' '; }
pull() {
    local x y
    read -r x y <<< "$(place "$1")"
    hand drag "$x" "$y" "$x" $((y + $2))
}
clock() { perl -MTime::HiRes=time -e 'printf "%.3f\n", time'; }
at() { echo "at $1 $(clock)" >> "$round"; }
gaps() { python3 "$here/tests/gaps.py" "$1" "$work/one.txt" "$work/two.txt" "${@:2}"; }
# The hands for about 8 seconds, and then 20 seconds in which nothing else runs here. In run 51720535046, 7 of the 8 late
# blocks came within about two seconds of a picture of the screen.
measure() {
    round=$work/round$1.txt
    at volume; pull volume "$2"
    at low; pull low $((0 - $2 * 9 / 10))
    at filter; pull filter $(($2 * 9 / 10))
    # shellcheck disable=SC2046
    at ear; hand press $(place ear)
    sleep 3
    one=$(said mix)
    at quiet
    sleep 20
    at end
    two=$(said mix)
    # The page writes once a second. gaps.py says no when its lines are older than the end.
    sleep 2.5
    cp "$library" "$work/copy.sqlite" && sqlite3 "$work/copy.sqlite" "SELECT name FROM own_lists WHERE gone = 0 AND
        (name LIKE 'gaps% when=%' OR name LIKE 'recent now=%' OR name LIKE 'lates now=%')" | tee -a "$round"
}

"$work/control" > "$work/one.txt" &
"$work/control" > "$work/two.txt" &
from=$(clock)
sleep 60
gaps alone "$from" "$(clock)"
if [[ $(pgrep -f "^$work/control" | wc -l) -ne 2 ]]; then result "two controls play beside the app" "NO: $(cat "$work/one.txt" "$work/two.txt")"; end; fi

open "$app"
for _ in $(seq 40); do places=$(said places) && [[ -n $places ]] && break; sleep 1; done
if [[ -z $places || $places == *nowhere* ]]; then
    result "two songs come onto the decks" "NO: ${places:-the page said nothing}, $(said mix)"
    end
fi
result "two songs come onto the decks" yes
# shellcheck disable=SC2046
hand press $(place playA)
# shellcheck disable=SC2046
hand press $(place playB)
sleep 3
now=$(said mix)
if [[ $(of playing "$now") != 2 ]]; then result "both decks play" "NO: $now"; end; fi
result "both decks play" yes

measure 1 -50
printf '%s\n' "$one" "$two"
if holds "$(of volume "$one") > .2 and $(of low "$one") < -.3 and $(of filter "$one") > .3 and $(of ear "$one") == 1"; then
    result "the volume, the Low, the filter and the headphones follow the mouse" yes
else
    result "the volume, the Low, the filter and the headphones follow the mouse" "NO: $one"
fi
if holds "$(of room "$one") > .05 and $(of phones "$one") > .05"; then
    result "the room and the headphones get music" yes
else
    result "the room and the headphones get music" "NO: $one"
fi
# Both songs go on exactly as fast as the clock, at the tempo that they have.
if holds "all(abs($(of t "$two") - $(of t "$one") - x) < .3 for x in ($(of a "$two") - $(of a "$one"), $(of b "$two") - $(of b "$one")))"; then
    result "both songs keep their tempo for 20 seconds" yes
else
    result "both songs keep their tempo for 20 seconds" "NO: from $one to $two"
fi
gaps judge "$work/round1.txt"
verdict=$?
if [[ $verdict == 3 ]]; then
    # The other way, so that each control moves again.
    measure 2 50
    printf '%s\n' "$one" "$two"
    gaps judge "$work/round1.txt" "$work/round2.txt"
    verdict=$?
fi
if [[ $verdict == 0 ]] && holds "$(of blocks "$two") - $(of blocks "$one") > 1000"; then
    result "the app loses no more sound than the Mac takes from every program" "yes, on $(of out "$two"): $(of blocks "$two") blocks, $(of gaps "$two") gaps in the music, the slowest took $(of slowest "$two") of its time, $(of late "$two") late in all"
else
    result "the app loses no more sound than the Mac takes from every program" "NO, see VERDICT above: $two"
fi
pkill -TERM -f "^$work/control" && sleep 1
tail -qn 1 "$work/one.txt" "$work/two.txt"

# How much the pictures cost, so that a late block can be told from one of the app.
for _ in 1 2 3; do screencapture -x "$to/mix.png"; sleep 2; done
three=$(said mix)
echo "MEASURED: three pictures of the screen made $(($(of gaps "$three") - $(of gaps "$two"))) blocks late."

osascript -e 'tell application "Decks" to quit'
for _ in $(seq 20); do alive || break; sleep 0.5; done
if alive; then result "it quits while both decks play" NO; else result "it quits while both decks play" yes; fi
end
