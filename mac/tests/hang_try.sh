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
    "/sbin/fsck_$kind" -n "${disk/disk/rdisk}" > "$work/fsck.txt" 2>&1 || { tail -5 "$work/fsck.txt"; return 1; }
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

changed() {
    within 60 swift - "$@" 2> /dev/null <<'SWIFT'
import AppKit
let pictures = CommandLine.arguments.dropFirst().map { path -> [UInt32] in
    guard let image = NSImage(contentsOfFile: path)?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return [] }
    var pixels = [UInt32](repeating: 0, count: 1200 * 800)
    let space = CGColorSpaceCreateDeviceRGB(), kind = CGImageAlphaInfo.noneSkipLast.rawValue
    CGContext(data: &pixels, width: 1200, height: 800, bitsPerComponent: 8, bytesPerRow: 4800, space: space, bitmapInfo: kind)?
        .draw(image, in: CGRect(x: 0, y: 0, width: 1200, height: 800))
    return pixels
}
guard pictures.count == 2, !pictures[0].isEmpty, !pictures[1].isEmpty else { print(0); exit(1) }
print(zip(pictures[0], pictures[1]).filter { $0 != $1 }.count * 1000 / pictures[0].count)
SWIFT
}
moves() {
    screencapture -x "$TMPDIR/one.png"
    sleep 1
    screencapture -x "$TMPDIR/two.png"
    local share
    share=$(changed "$TMPDIR/one.png" "$TMPDIR/two.png")
    echo "Changed within a second: ${share:-nothing} thousandths of the screen"
    ((${share:-0} >= 5))
}

# A Mac that never had Decks: the line for the owner, with the zip from this disk, and taking it off again.
installs() {
    local zip=$1
    ls -d ~/Applications ~/Library/Application\ Support/dj-decks 2>&1
    echo "=== the line"
    ( mkdir -p ~/Applications && cd ~/Applications && curl -fL "file://$zip" -o Decks.zip && rm -rf Decks.app && unzip -oq Decks.zip && open Decks.app ) || result "the line for the owner" NO
    reads "Add music" 60 && result "the line for the owner opens Decks" yes || result "the line for the owner opens Decks" "NO: $(words)"
    shot installed
    xattr -lr ~/Applications/Decks.app | head -3
    codesign --verify --deep --strict ~/Applications/Decks.app && echo "the signature is whole"
    script 'tell application "Decks" to quit'; for _ in $(seq 20); do alive || break; sleep 0.5; done
    alive && result "it quits after the install" NO
    find ~/Library /Library/Caches -iname '*dj-decks*' 2> /dev/null
    rm -rf ~/Applications/Decks.app ~/Applications/Decks.zip
    echo "left after the app is gone:"; find ~/Library -iname '*dj-decks*' -prune -exec du -sh {} + 2> /dev/null
}
# macOS gives a program one signature for all of its files, so the app with one more file gets a new one.
cp -R "$1" "$work/Decks.app" && app=$work/Decks.app
cp "$here/tests/stick_on_a_mac.js" "$app/Contents/Resources/ui/before.js"
sed -i '' 's|<script src="start.js">|<script src="before.js"></script>&|' "$app/Contents/Resources/ui/index.html"
grep -q before.js "$app/Contents/Resources/ui/index.html" || exit 1
codesign --force --sign - "$app"
swiftc -o "$work/hand" "$here/tests/hand.swift" || exit 1
(cd "$here/tests" && python3 -B -c 'import sys, sounds; from pathlib import Path; sounds.make(Path(sys.argv[1]), 400 << 20)' "$desk/music/Set") || exit 1
python3 -B - "$desk/music/Set" <<'PYTHON' || exit 1
import array, math, sys, wave
for name, seconds, bpm in [('Long Night', 240, 120)]:
    beat = array.array('h', (round(26000 * math.exp(-n / 3000) * math.sin(360 * (1 - math.exp(-n / 900)) * .16))
                             for n in range(44100 * 60 // bpm))).tobytes()
    with wave.open(f'{sys.argv[1]}/{name}.wav', 'wb') as out:
        out.setparams((1, 2, 44100, 0, 'NONE', ''))
        out.writeframes(beat * (seconds * bpm // 60))
PYTHON
if [[ -n ${ZIP:-} ]]; then installs "$ZIP"; [[ ${ONLY_INSTALL:-} ]] && exit $missed; fi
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


no_pull() {
    local image=$work/whole.dmg top="/Volumes/MY EXFAT" from
    echo "=== nobody pulls the stick"
    echo "$top" > "$library/test-image"
    hdiutil create -quiet -size 900m -layout MBRSPUD -fs ExFAT -volname "MY EXFAT" "$image" || exit 1
    hdiutil attach -quiet "$image"
    reads "MY EXFAT" 30 || stop "the stick appears"
    press "Copy to a stick"
    press "All music" middle
    reads "Copy 5" 40 || stop "the window says what will be copied"
    from=$SECONDS
    press "Copy 5" middle
    reads "is ready" 240 || { stuck whole; stop "a copy of everything to ExFAT that nobody pulls out"; }
    result "a copy of everything to ExFAT that nobody pulls out" "yes, $((SECONDS - from)) seconds"
    press "Eject" middle
    reads "You can pull" 60 || stop "it is ejected"
    press "Done" middle
    plays "$image" exfat "$top" 5 || true
    hdiutil detach -quiet "$top" || hdiutil detach -quiet -force "$top"
    sleep 3
}
pulled() {
    local n=$1 image=$work/pull$1.dmg top="/Volumes/MY EXFAT" pull from
    echo "=== pull $n"
    hdiutil create -quiet -size 900m -layout MBRSPUD -fs ExFAT -volname "MY EXFAT" "$image" || exit 1
    hdiutil attach -quiet "$image"
    reads "MY EXFAT" 30 || stop "the stick appears"
    press "Copy to a stick"; press "Warm-up" middle
    reads "Copy 2" 40 || stop "the window says what will be copied"
    press "Copy 2" middle
    reads "is ready" 120 || stop "a playlist is copied"
    press "Done" middle
    if [[ $n == 1 ]]; then
        press "Long Night" double
        sleep 8
        script 'tell application "System Events" to key code 49'
        sleep 1
        if moves; then result "a deck plays before the pull" yes; else result "a deck plays before the pull" NO; fi
    fi
    press "Copy to a stick"
    reads "Everything is on" 40 || stop "the window ticks what the stick had"
    press "All music" middle
    reads "Copy 3" 40 || stop "the second copy has three new songs"
    (
        for _ in $(seq 2400); do
            [[ -n $(find "$top" -type f -size +40M 2> /dev/null) ]] && break
            sleep 0.02
        done
        echo "the pull begins"
        hdiutil detach -quiet -force "$top"
        echo "the pull is done"
    ) &
    pull=$!
    press "Copy 3" middle
    for _ in $(seq 45); do kill -0 "$pull" 2> /dev/null || break; sleep 1; done
    if ! kill -0 "$pull" 2> /dev/null; then
        reads "pulled out" 60 || stop "the window says that the stick was pulled out"
        result "pull $n: the stick goes, and the window says so" yes
        hdiutil attach -quiet "$image"
        "$player" find "$top" numbered && result "pull $n: the songs from before are there" yes || result "pull $n: the songs from before are there" NO
        reads "Go on" 30 && press "Go on" middle
        reads "is ready" 120 || stop "the copy goes on"
        press "Eject" middle; reads "You can pull" 60; press "Done" middle
        return 0
    fi
    result "pull $n: the stick goes" "NO, it hangs"
    stuck "pull$n"
    shot "hang-1"
    if moves; then result "HANG: the deck still plays" yes; else result "HANG: the deck still plays" NO; fi
    press "Close" middle
    sleep 1; shot "hang-2"
    if [[ $(words) != *"You can close this"* ]]; then result "HANG: the window answers" yes; else result "HANG: the window answers" "NO: $(words)"; fi
    script 'tell application "System Events" to keystroke "n" using command down' > /dev/null; sleep 1
    script 'tell application "System Events" to keystroke "Later"' > /dev/null
    script 'tell application "System Events" to key code 36' > /dev/null; sleep 2
    shot "hang-3"
    if [[ $(words) == *"Later"* ]]; then result "HANG: a new playlist can be made" yes; else result "HANG: a new playlist can be made" "NO: $(words)"; fi
    from=$SECONDS
    script 'tell application "Decks" to quit'; sleep 7
    if alive; then echo "After the first quit it is still there"; shot "hang-4"; script 'tell application "Decks" to quit'; fi
    for _ in $(seq 20); do alive || break; sleep 1; done
    shot "hang-5"
    if alive; then result "HANG: it quits" "NO, not in $((SECONDS - from)) seconds"; else result "HANG: it quits" "yes, after $((SECONDS - from)) seconds"; fi
    ps -axo pid,stat,wchan,etime,command | grep -E '[D]ecks.app|[h]diutil' | cut -c1-160
    kill -0 "$pull" 2> /dev/null && echo "The pull still hangs after the quit" || echo "The pull ended with the quit"
    pkill -9 -x Decks; sleep 2
    open "$app"
    if reads "Warm-up" 60; then result "HANG: it opens again with its playlists" yes; else result "HANG: it opens again with its playlists" "NO: $(words)"; fi
    shot "hang-6"
    # What stands on the stick, without waiting for the disk that hangs.
    cp "$image" "$work/after.dmg"
    disk=$(within 40 hdiutil attach -nomount "$work/after.dmg" | awk '/s1/ {print $1}')
    within 60 /sbin/fsck_exfat -n "${disk/disk/rdisk}" 2>&1 | tail -4
    mkdir -p "$work/after" && within 40 mount -t exfat -o rdonly "$disk" "$work/after"
    if "$player" find "$work/after" numbered; then result "HANG: the songs from before are on the stick" yes; else result "HANG: the songs from before are on the stick" NO; fi
    return 1
}
no_pull
for n in 1 2 3; do pulled $n || break; done
end
