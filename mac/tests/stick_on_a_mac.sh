#!/bin/bash
# From the new window to a stick and to the player, on a real Mac, for the throwaway Macs of GitHub. A disk image plays the
# stick, once as FAT32 and once as exFAT. A mouse copies a playlist and ejects the stick, and the player finds the playlist
# in its order and plays the corrected song. Then the stick is pulled out in the middle of the next copy: the player still
# finds the first one, and the copy goes on when the stick is in again.
#   stick_on_a_mac.sh DECKS.app DECK-PLAY DECK-SCREEN PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
player=$2 screen=$3 to=$4 missed=0
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(uname -s) != Darwin ]]; then
    echo "Only for a throwaway Mac of GitHub. This would take over the screen, the mouse and the disks of the computer."
    exit 1
fi
export TMPDIR=${TMPDIR:-/tmp}
work=$(cd "$(mktemp -d "$TMPDIR/stick.XXXXXX")" && pwd -P) desk=$HOME/stick-check
library="$HOME/Library/Application Support/dj-decks"
mkdir -p "$to" "$desk/music/Set"

within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
alive() { pgrep -x Decks > /dev/null; }
shot() { screencapture -x "$to/stick-$1.png" || echo "NOT DONE: no picture $1"; }
script() { within 20 osascript -e "$1" 2>&1; }
result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=A stick on a Mac::$1: $2"
        missed=1
    fi
}
end() {
    pkill -f "^$app/Contents/MacOS/Decks"
    for top in "/Volumes/MY FAT" "/Volumes/MY EXFAT"; do within 10 test -e "$top" && within 20 hdiutil detach -quiet -force "$top"; done
    # The steps after this one find the library of the steps before.
    rm -rf "$library"
    [[ -d $work/library ]] && mv "$work/library" "$library"
    exit $missed
}
stop() {
    shot failed
    result "$1" "NO. On the screen: $(words)"
    log show --last 3m --style compact --predicate 'process == "Decks"' > "$to/stick-log.txt" 2>&1
    end
}
# Which program waits for the stick, and for what in macOS.
stuck() {
    ps -axo pid,ppid,stat,wchan,etime,command | grep -iE '[h]diutil|[d]iskimage|[D]ecks.app|[f]ind /Vol|[d]iskarb|[f]skit|[e]xfat' | cut -c1-200
    within 20 sudo sample Decks 2 -file "$to/stick-$1-decks.txt" > /dev/null 2>&1
    within 90 sudo spindump -notarget 3 10 -file "$to/stick-$1-everybody.txt" > /dev/null 2>&1
    within 20 lsof -c Decks 2> /dev/null | grep /Volumes
}
hand() {
    screencapture -x "$work/now.png"
    within 30 "$work/hand" "$1" "$work/now.png" "${@:2}" 2> /dev/null | tail -n 1
}
words() { hand words; }
reads() {
    for _ in $(seq "${2:-15}"); do
        [[ $(words) == *"$1"* ]] && return
        sleep 0.5
    done
    return 1
}
# Clicks on these words, in the open dialog with `middle`.
press() {
    local said
    for _ in 1 2 3 4; do
        said=$(hand "${2:-click}" "$1")
        [[ $said == clicked* ]] && { echo "$said"; sleep 0.5; return; }
        [[ $said =~ ^at\ ([0-9]+)\ ([0-9]+)$ ]] &&
            script "tell application \"System Events\" to click at {${BASH_REMATCH[1]}, ${BASH_REMATCH[2]}}" && return
        sleep 0.5
    done
    stop "“$1” can be clicked, but: $said"
}
sums() { (cd "$desk/music" && find . -type f -exec shasum -a 256 {} + | sort); }

# The file system is a clean one, and the player finds this many songs, the playlist in its order, and the corrected beats.
plays() {
    local image=$1 kind=$2 top=$3 songs=$4 disk
    disk=$(hdiutil attach -nomount "$image" | awk '/s1/ {print $1}')
    "/sbin/fsck_${kind%[0-9]}" -n "${disk/disk/rdisk}" > "$work/fsck.txt" 2>&1 || { tail -5 "$work/fsck.txt"; return 1; }
    hdiutil detach -quiet "${disk%s1}" && hdiutil attach -quiet "$image" || return 1
    "$player" find "$top" numbered && DECK_PLAY=$player python3 -B "$here/tests/sounds.py" play "$top" "$work" || return 1
    (cd "$here/tests" && DECK_SCREEN=$screen python3 -B - "$top" "$songs" <<'PYTHON')
import sys
from journey import Player, ready
with Player(sys.argv[1]) as player:
    ready(player, int(sys.argv[2]))
    titles = player.open('Warm-up')
    assert titles == ['Quiet', 'Numbered'], titles
print(f'The player has {sys.argv[2]} songs, and Warm-up is', ', '.join(titles))
PYTHON
}

copy() {
    local format=$1 kind=$2 name=$3 image=$work/$2.dmg top=/Volumes/$3
    echo "== $format"
    echo "$top" > "$library/test-image"
    hdiutil create -quiet -size 900m -layout MBRSPUD -fs "$format" -volname "$name" "$image" || exit 1
    hdiutil attach -quiet "$image" && echo "a picture" > "$top/holiday.jpg"
    if ! reads "$name" 10 && [[ $(words) == *"removable volume"* ]]; then
        shot "$kind-asks"
        echo "macOS asks whether Decks may use the stick"
        press "Allow"
    fi
    reads "$name" 30 || stop "$format: the stick appears by itself"
    result "$format: the stick appears by itself" yes

    press "Copy to a stick"
    press "Warm-up" middle
    reads "Copy 2" 40 || stop "$format: the window says what will be copied"
    shot "$kind-1-plan"
    press "Copy 2" middle
    reads "is ready" 120 || stop "$format: a playlist is copied"
    shot "$kind-2-ready"
    press "Eject" middle
    reads "You can pull" 60 || stop "$format: the stick is ejected"
    [[ ! -e $top ]] || stop "$format: the stick is ejected, but it is still there"
    press "Done" middle
    result "$format: a playlist is copied, and the stick is ejected" yes
    plays "$image" "$kind" "$top" 2 || stop "$format: the player plays the corrected song and has the playlist"
    result "$format: the player plays the corrected song and has the playlist" yes

    # The next copy has a file of 400 MB. The stick goes while that is half there.
    reads "$name" 30 || stop "$format: the stick appears again"
    press "Copy to a stick"
    reads "Everything is on" 40 || stop "$format: the window ticks what the stick had, and says that nothing is new"
    press "All music" middle
    reads "Copy 2" 40 || stop "$format: the second copy has two new songs"
    (
        for _ in $(seq 2400); do
            [[ -n $(find "$top" -type f -size +40M 2> /dev/null) ]] && break
            sleep 0.02
        done
        hdiutil detach -quiet -force "$top"
    ) &
    local pull=$!
    press "Copy 2" middle
    for _ in $(seq 60); do kill -0 "$pull" 2> /dev/null || break; sleep 1; done
    if kill -0 "$pull" 2> /dev/null; then
        # In run 51729364181 this took more than four minutes on macOS 15 with ExFAT, until the step ended.
        stuck "$kind"
        stop "$format: the stick goes in the middle of a copy within a minute"
    fi
    reads "pulled out" 60 || stop "$format: the window says that the stick was pulled out"
    shot "$kind-3-pulled"
    [[ ! -e $top ]] || stop "$format: nothing is written on the Mac in place of the stick"
    result "$format: pulled out in the middle, and the window says so" yes
    hdiutil attach -quiet "$image" || stop "$format: macOS takes the stick again"
    "$player" find "$top" numbered || stop "$format: the player still finds what was there before"
    result "$format: the player still finds what was there before" yes
    reads "Go on" 30 && press "Go on" middle
    reads "is ready" 120 || stop "$format: the copy goes on"
    shot "$kind-4-went-on"
    press "Eject" middle
    reads "You can pull" 60 || stop "$format: the stick is ejected after the second copy"
    press "Done" middle
    plays "$image" "$kind" "$top" 4 || stop "$format: the player has all songs after the second copy"
    [[ $(cat "$top/holiday.jpg") == "a picture" ]] || stop "$format: the owner's own file is the same"
    result "$format: the copy goes on, and the player has all songs" yes
    ls -R "$top" | head -30
    hdiutil detach -quiet "$top" || hdiutil detach -quiet -force "$top"
}

# macOS gives a program one signature for all of its files, so the app with one more file gets a new one.
cp -R "$1" "$work/Decks.app" && app=$work/Decks.app
cp "$here/tests/stick_on_a_mac.js" "$app/Contents/Resources/ui/before.js"
sed -i '' 's|<script src="start.js">|<script src="before.js"></script>&|' "$app/Contents/Resources/ui/index.html"
grep -q before.js "$app/Contents/Resources/ui/index.html" || exit 1
codesign --force --sign - "$app"
swiftc -o "$work/hand" "$here/tests/hand.swift" || exit 1
(cd "$here/tests" && python3 -B -c 'import sys, sounds; from pathlib import Path; sounds.make(Path(sys.argv[1]), 400 << 20)' "$desk/music/Set") || exit 1
before=$(sums)
pkill -x Decks && sleep 1
[[ -d $library ]] && mv "$library" "$work/library"
mkdir -p "$library"

echo "== The music"
open "$app"
reads "Add music" 60 || stop "the window opens"
press "Add music"
# Without another input, as window_on_a_mac.sh says.
reads "music to analyse" 40 || result "the panel for folders comes by itself" NO
script 'tell application "System Events" to keystroke "g" using {command down, shift down}'
sleep 2
script "tell application \"System Events\" to keystroke \"$desk/music\""
sleep 1
for _ in 1 2 3; do
    script 'tell application "System Events" to key code 36'
    sleep 2
    [[ $(words) == *"music to analyse"* ]] || break
done
reads "Warm-up" 180 || stop "the songs and the playlist are there"

for n in 1 2 3; do echo "=== number $n"; copy ExFAT "exfat$n" "MY EXFAT"; done

script 'tell application "Decks" to quit'
for _ in $(seq 20); do alive || break; sleep 0.5; done
if alive; then result "it quits" NO; else result "it quits" yes; fi
if [[ $before == "$(sums)" ]]; then result "the music files are the same" yes; else result "the music files are the same" NO; fi
[[ -n $(find ~/Library/Logs/DiagnosticReports -iname 'Decks*' -newer "$work/hand" 2> /dev/null) ]] && result "it never crashed" NO
end
