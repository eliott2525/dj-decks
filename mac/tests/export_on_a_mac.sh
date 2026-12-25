#!/bin/bash
# The whole way on a real Mac, for the throwaway Macs of GitHub: the app starts, takes a small folder of calculated
# sound, one beat is corrected, the tracks go to a new folder through the Mac's own folder panel, and the player finds
# and plays the corrected one. It types and presses in the app as a person does, so nobody should use the Mac meanwhile.
#   export_on_a_mac.sh DECKS.app DECK-PLAY PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
app=$1 player=$2 to=$3
desk=$HOME/decks-check

# It takes over a whole Mac, so nobody can start it by accident on a Mac that is used.
disposable() {
    [[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(uname -s) == Darwin ]] && return
    echo "Only for a throwaway Mac of GitHub. This would take over the screen, the mouse and the sound of the computer."
    exit 1
}
disposable
mkdir -p "$to" "$desk/music/Set" "$desk/out" "$desk/work"

# Runs a command for at most this many seconds. macOS has no `timeout`.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
alive() { pgrep -x Decks > /dev/null; }
shot() { screencapture -x "$to/$1.png" || echo "NOT DONE: no picture $1"; }

stop() {
    echo "FAILED: $1"
    shot "failed${extra:+-$extra}"
    echo "On the screen: $(words)"
    echo "macOS says: $(told)"
    echo "Beside it: $(cat "$TMPDIR/beside")"
    log show --last 3m --style compact --predicate 'process == "Decks"' > "$to/log.txt" 2>&1
    find ~/Library/Logs/DiagnosticReports -iname 'Decks*' -exec cp {} "$to/" \; 2> /dev/null
    # An extra part ends alone, and the app goes on.
    [[ ${extra:-} ]] && exit 1
    # The next check starts the app itself. Only the one that is tested here is stopped.
    pkill -f "^$app/Contents/MacOS/Decks"
    exit 1
}

# Takes a picture of the screen and gives what `hand` says about it. That is one line, the last one: macOS writes
# messages of its own before it.
hand() {
    screencapture -x "$TMPDIR/now.png"
    within 30 "$TMPDIR/hand" "$1" "$TMPDIR/now.png" "${@:2}" 2> "$TMPDIR/beside" | tail -n 1
}

# Everything that can be read on the screen.
words() { hand words; }

# The same from macOS itself, when it knows what is on the page.
told() {
    within 60 osascript 2>&1 <<'APPLE'
set seen to ""
tell application "System Events" to tell process "Decks"
    -- First into a variable. A loop over the property itself runs over nothing, without an error.
    set everything to entire contents of window 1
    repeat with e in everything
        try
            if role of e is "AXStaticText" then set seen to seen & " | " & ((value of e) as text)
            if role of e is "AXButton" then set seen to seen & " | " & ((name of e) as text)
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
        # GitHub ends this step after 11 minutes. Before that there must be time to say what was on the screen.
        ((SECONDS < 540)) || stop "no time left while waiting for: $1"
        said=$(words)
        [[ $said == *"$1"* ]] || said=$(told)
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

# Clicks on this text with the mouse. When that isn't possible, macOS clicks there or presses the button itself.
press() {
    local said other=""
    for _ in 1 2 3 4 5; do
        said=$(hand click "$1")
        # The line under the mouse has to have the wanted words.
        [[ $said == clicked* ]] && grep -qiF -e "$1" <<< "$said" && { echo "Mouse: $said"; sleep 1; return; }
        if [[ $said =~ ^at\ ([0-9]+)\ ([0-9]+)$ ]]; then
            other=$(within 20 osascript -e \
                "tell application \"System Events\" to click at {${BASH_REMATCH[1]}, ${BASH_REMATCH[2]}}" 2>&1) \
                && { echo "Clicked by macOS: $1 $said"; sleep 1; return; }
        fi
        other+=$(element press AXButton "$1")
        [[ $other == *"done "* ]] && { echo "Pressed by macOS: $1"; sleep 1; return; }
        sleep 1
    done
    stop "no button $1: $said $other"
}

type_in() {
    within 20 osascript -e "tell application \"System Events\" to keystroke \"$1\"" || stop "can't type"
    sleep 0.7
}
key() {
    within 20 osascript -e "tell application \"System Events\" to key code $1" || stop "can't press a key"
    sleep "${2:-0.7}"
}

# Whether the Mac's folder panel is open. It hangs on the window, and it has the sentence that the app gave it.
panel() {
    local sheets
    sheets=$(within 20 osascript -e \
        'tell application "System Events" to tell process "Decks" to count sheets of window 1' 2>&1)
    # A message of an error begins with a number too.
    [[ $sheets =~ ^[1-9]$ || $(words) == *"$1"* ]]
}

# Presses the button that opens the folder panel. There Command-Shift-G takes a path, Return goes to it, and Return
# again chooses it.
pick() {
    local button=$1 path=$2 sentence=$3 name=$4 open=""
    press "$button"
    for _ in 1 2 3 4 5; do panel "$sentence" && { open=yes; break; }; sleep 1; done
    [[ $open ]] || stop "the Mac's folder panel didn't open"
    echo "The Mac's folder panel is open"
    shot "panel-$name"
    within 20 osascript -e 'tell application "System Events" to keystroke "g" using {command down, shift down}' \
        || stop "can't type in the panel"
    sleep 2
    type_in "$path"
    sleep 1
    key 36 2
    shot "panel-$name-there"
    for _ in 1 2 3; do
        key 36 2
        panel "$sentence" || { echo "The Mac's folder panel has closed after $path"; return; }
    done
    stop "the folder panel is still open"
}

export TMPDIR=${TMPDIR:-/tmp}
swiftc -o "$TMPDIR/hand" "$here/tests/hand.swift" || exit 1
python3 -B "$here/tests/sounds.py" make "$desk/music/Set" || exit 1
sums() { (cd "$desk/music" && find . -type f -exec shasum -a 256 {} + | sort); }
before=$(sums)

echo "== The app starts"
open "$app" || stop "macOS doesn't open the app"
sleep 6
alive || stop "the app isn't running after 6 seconds"
shot start
reads "Add your music" 30

echo "== A small folder"
pick "Add folder" "$desk/music" "music to analyse" music
reads "Numbered" 120
reads "4 tracks" 60
# The bar at the bottom has gone, so the preparation has ended.
for _ in $(seq 60); do [[ $(words) == *Cancel* ]] || break; sleep 1; done
shot prepared

echo "== One correction: 120 BPM, first beat at 0.501 s"
press "Search"
type_in numbered
# The search has left one track, and it is the right one.
reads "1 track"
said=$(words)
[[ $said == *Numbered* && $said != *Quiet* && $said != *Large* ]] || stop "the search found something else: $said"
echo "The search shows only Numbered"
shot search
key 36
key 36 1
# It is noise, so nobody has found beats in it, and the playhead stands at the beginning.
reads "Create grid"
reads "Numbered"
shot editor
press "Tempo"
type_in 120
key 36 2
press "+1 beat"
press "+1 ms"
sleep 1
# Whether it is really 0.501 s, the player says at the end.
if [[ "$(words) $(told)" == *0.501* ]]; then echo "The window shows 0.501 s"; else echo "NOT READ: 0.501 s"; fi
shot corrected
key 53 1

echo "== The test export"
press "Test export"
reads "without beats"
pick "Choose where" "$desk/out" "may create" out
reads "Creates"
shot dialog
press "Create folder"
reads "exported to" 60
shot exported
ls -R "$desk/out" | head -40
[[ $(ls "$desk/out") == "Decks test" ]] || stop "there is something else than one new folder"

# This part presses a menu that macOS draws. When a script can't do that here, it says so, and the rest still counts.
echo "== An own playlist"
own() {
    extra=playlist
    mkdir -p "$desk/out-playlist"
    press "Numbered"
    press "Add to playlist"
    type_in "New"
    key 36 2
    # The new playlist is open, and its name is chosen.
    type_in "Tonight"
    key 36 1
    reads "Tonight" 5
    reads "take" 5
    shot playlist
    press "Test export"
    reads "1 track," 5
    pick "Choose where" "$desk/out-playlist" "may create" out-playlist
    reads "Creates"
    press "Create folder"
    reads "exported to" 60
    [[ $(ls "$desk/out-playlist") == "Decks test" ]] || stop "there is something else than one new folder"
}
if (own); then
    playlist=yes
else
    echo "NOT DONE: an own playlist on a Mac"
    # Out of a menu, a panel or a dialog that is still open.
    key 53; key 53
fi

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
if [[ ${playlist:-} ]]; then
    "$player" find "$desk/out-playlist/Decks test" || stop "the player doesn't find the own playlist"
    echo "RESULT: an own playlist was made and exported"
fi
echo "RESULT: prepared, corrected, exported, found and played on $(sw_vers -productVersion), $(sysctl -n hw.model)"
