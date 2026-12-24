#!/bin/bash
# The whole way on a real Mac, for the throwaway Macs of GitHub: the app starts, takes a small folder of calculated
# sound, one beat is corrected, the tracks go to a new folder through the Mac's own folder panel, and the player finds
# and plays the corrected one. It types and presses in the app as a person does, so nobody should use the Mac meanwhile.
#   export_on_a_mac.sh DECKS.app DECK-PLAY PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
app=$1 player=$2 to=$3
desk=$HOME/decks-check
mkdir -p "$to" "$desk/music/Set" "$desk/out" "$desk/work"

# Runs a command for at most this many seconds. macOS has no `timeout`.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
alive() { pgrep -x Decks > /dev/null; }
shot() { screencapture -x "$to/$1.png" || echo "NOT DONE: no picture $1"; }

stop() {
    echo "FAILED: $1"
    shot failed
    echo "In the window: $(words)"
    log show --last 3m --style compact --predicate 'process == "Decks"' > "$to/log.txt" 2>&1
    find ~/Library/Logs/DiagnosticReports -iname 'Decks*' -exec cp {} "$to/" \; 2> /dev/null
    exit 1
}

# Everything that can be read in the window.
words() {
    within 60 osascript 2>&1 <<'APPLE'
set seen to ""
tell application "System Events" to tell process "Decks"
    -- First into a variable. A loop over the property itself runs over nothing, without an error.
    set everything to entire contents of window 1
    repeat with e in everything
        try
            if role of e is "AXStaticText" then set seen to seen & " | " & ((value of e) as text)
        end try
    end repeat
end tell
return seen
APPLE
}

# Waits until the window says this.
reads() {
    local said
    for _ in $(seq "${2:-20}"); do
        said=$(words)
        [[ $said == *"$1"* ]] && { echo "It says: $1"; return; }
        alive || stop "the app stopped while waiting for: $1"
        sleep 1
    done
    stop "the window never said: $1"
}

# Does something with the first element of this role whose name has these words.
element() {
    within 60 osascript - "$1" "$2" "$3" 2>&1 <<'APPLE'
on run {verb, kind, wanted}
    set seen to ""
    tell application "System Events" to tell process "Decks"
        set frontmost to true
        set everything to entire contents of window 1
        repeat with e in everything
            try
                if role of e is kind then
                    set called to ""
                    try
                        set called to called & (name of e as text)
                    end try
                    try
                        set called to called & "/" & (description of e as text)
                    end try
                    if called contains wanted then
                        if verb is "press" then
                            perform action "AXPress" of e
                        else if verb is "focus" then
                            set focused of e to true
                        end if
                        return "done " & called
                    end if
                    set seen to seen & " | " & called
                end if
            end try
        end repeat
    end tell
    return "nothing like that among " & (count of everything) & seen
end run
APPLE
}

press() {
    local said
    for _ in 1 2 3 4 5; do
        said=$(element press AXButton "$1")
        [[ $said == done* ]] && { echo "Pressed: $1"; sleep 1; return; }
        sleep 1
    done
    stop "no button $1: $said"
}

focus() {
    local said
    said=$(element focus "$1" "$2")
    [[ $said == done* ]] || stop "no $1 $2: $said"
    sleep 0.5
}

type_in() {
    within 20 osascript -e "tell application \"System Events\" to keystroke \"$1\"" || stop "can't type"
    sleep 0.7
}
key() {
    within 20 osascript -e "tell application \"System Events\" to key code $1" || stop "can't press a key"
    sleep "${2:-0.7}"
}

# The Mac's folder panel: Command-Shift-G takes a path, Return goes there, and Return again chooses it.
pick() {
    for _ in 1 2 3 4 5; do [[ $(panels) == 1 ]] && break; sleep 1; done
    [[ $(panels) == 1 ]] || stop "the Mac's folder panel didn't open"
    sleep 1
    shot "panel-$2"
    within 20 osascript -e 'tell application "System Events" to keystroke "g" using {command down, shift down}' \
        || stop "can't type in the panel"
    sleep 2
    type_in "$1"
    sleep 1
    key 36 2
    shot "panel-$2-there"
    key 36 2
    for _ in 1 2 3; do
        [[ $(panels) == 0 ]] && { echo "The Mac's folder panel gave $1"; return; }
        key 36 2
    done
    stop "the folder panel is still open"
}

# How many panels hang on the window.
panels() {
    within 20 osascript -e 'tell application "System Events" to tell process "Decks" to count sheets of window 1' 2>&1
}

python3 -B "$here/tests/sounds.py" make "$desk/music/Set" || exit 1
sums() { (cd "$desk/music" && find . -type f -exec shasum -a 256 {} + | sort); }
before=$(sums)

echo "== The app starts"
open "$app" || stop "macOS doesn't open the app"
sleep 6
alive || stop "the app isn't running after 6 seconds"
shot start
# WebKit tells what is on its page once somebody asks for it like this.
within 20 osascript -e 'tell application "System Events" to tell process "Decks"' \
    -e 'set value of attribute "AXEnhancedUserInterface" to true' -e 'end tell' || echo "NOT DONE: AXEnhancedUserInterface"
echo "It has $(within 60 osascript -e 'tell application "System Events" to tell process "Decks"' \
    -e 'set everything to entire contents of window 1' -e 'return count of everything' -e 'end tell' 2>&1) elements"
reads "Add your music" 30

echo "== A small folder"
press "Add folder"
pick "$desk/music" music
reads "Numbered" 120
reads "4 tracks" 60
# The bar at the top has gone, so the preparation has ended.
for _ in $(seq 120); do [[ $(element find AXButton "Cancel") == done* ]] || break; sleep 1; done
shot prepared

echo "== One correction: 120 BPM, first beat at 0.501 s"
focus AXTextField "Search"
type_in numbered
key 36
key 36 1
focus AXSlider "Track overview"
for _ in $(seq 13); do key 123 0.1; done
if [[ $(element press AXButton "Set at playhead") == done* ]]; then echo "It had beats already"; sleep 1; fi
focus AXTextField ""
within 20 osascript -e 'tell application "System Events" to keystroke "a" using command down'
type_in 120
key 36 1
press "+1 beat"
press "+1 ms"
[[ $(element find AXButton "0:00.501") == done* || $(words) == *"0:00.501"* ]] || stop "the first beat isn't at 0.501 s"
echo "The first beat is at 0.501 s"
shot corrected
press "Back to list"

echo "== The test export"
press "Test export"
reads "4 tracks, "
press "Choose where"
pick "$desk/out" out
reads "Creates"
shot dialog
press "Create folder"
reads "exported to" 60
shot exported
ls -R "$desk/out" | head -40
[[ $(ls "$desk/out") == "Decks test" ]] || stop "there is something else than one new folder"

echo "== The app quits"
within 20 osascript -e 'tell application "Decks" to quit' || echo "NOT DONE: macOS didn't pass on the wish to quit"
for _ in $(seq 20); do alive || break; sleep 0.5; done
alive && stop "the app was still running 10 seconds after the wish to quit"
[[ $before == "$(sums)" ]] || stop "an original file was changed"
echo "The original files are the same"

echo "== The player"
"$player" find "$desk/out/Decks test" || stop "the player finds nothing"
DECK_PLAY=$player python3 -B "$here/tests/sounds.py" play "$desk/out/Decks test" "$desk/work" \
    || stop "the player doesn't play it"
echo "RESULT: prepared, corrected, exported, found and played on $(sw_vers -productVersion), $(sysctl -n hw.model)"
