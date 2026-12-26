#!/bin/bash
# Own playlists on a real Mac, made as a person does: the mouse clicks on "New playlist", the keys write the name, and
# songs come in with + and with the hand. What counts is what the library has saved, and not what the window shows. For
# the throwaway Macs of GitHub:   playlist_on_a_mac.sh DECKS.app PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
app=$1 to=$2 desk=$HOME/playlist-check missed=0
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(uname -s) != Darwin ]]; then
    echo "Only for a throwaway Mac of GitHub. This would take over the screen and the mouse of the computer."
    exit 1
fi
mkdir -p "$to" "$desk/Set"
export TMPDIR=${TMPDIR:-/tmp}
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
shot() { screencapture -x "$to/$1.png" || echo "NOT DONE: no picture $1"; }
script() { within 20 osascript -e "$1" 2>&1; }
result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=Playlists on a Mac::$1: $2"
        missed=1
    fi
}
hand() {
    screencapture -x "$TMPDIR/now.png"
    within 30 "$TMPDIR/hand" "$1" "$TMPDIR/now.png" "${@:2}" 2> /dev/null | tail -n 1
}
reads() {
    for _ in $(seq "${2:-15}"); do
        [[ $(hand words) == *"$1"* ]] && return
        sleep 1
    done
    return 1
}
press() {
    local said
    for _ in 1 2 3; do
        said=$(hand "${2:-click}" "$1")
        [[ $said == clicked* ]] && { echo "$said"; sleep 0.7; return; }
        sleep 1
    done
    echo "Not clicked: $1, $said"
    return 1
}
keys() { script "tell application \"System Events\" to keystroke \"$1\"" > /dev/null; sleep 0.4; }
code() { script "tell application \"System Events\" to key code $1" > /dev/null; sleep 0.7; }
RETURN=36 ESCAPE=53

store=$(python3 -c "import pathlib; print(pathlib.Path.home() / 'Library/Application Support/dj-decks')")
# All own playlists with the number of their songs, as "Name=2, Other=0".
saved() {
    local file
    file=$(find "$store" -name library.sqlite 2> /dev/null | head -n 1)
    [[ -n $file ]] || { echo "no library"; return; }
    python3 - "$file" <<'PYTHON'
import sqlite3, sys
db = sqlite3.connect(f'file:{sys.argv[1]}?mode=ro', uri=True)
names = [row[1] for row in db.execute('PRAGMA table_info(own_lists)')]
rows = [dict(zip(names, row)) for row in db.execute('SELECT * FROM own_lists')]
def many(row):
    items = next((row[n] for n in ('items', 'songs') if n in row), b'')
    return items if isinstance(items, int) else len(items or b'')
print(', '.join(f"{row['name']}={many(row)}" for row in rows if not row.get('gone')) or 'none')
PYTHON
}
# Whether a playlist is saved within three seconds, with songs or without.
has() {
    local now
    for _ in $(seq 15); do
        now=$(saved)
        if [[ ${2:-} == songs ]]; then [[ $now =~ $1=[1-9] ]] && return; else [[ $now == *"$1="* ]] && return; fi
        sleep 0.2
    done
    return 1
}
check() {
    if has "$2" "${3:-}"; then result "$1" "yes. Saved: $(saved)"; else
        shot "missed-$2"
        result "$1" "NO. Saved: $(saved). On the screen: $(hand words)"
    fi
}

swiftc -o "$TMPDIR/hand" "$here/tests/hand.swift" || exit 1
python3 -B - "$desk/Set" <<'PYTHON' || exit 1
import array, math, sys, wave
for name, bpm in [('Long Night', 120), ('Paper Moon', 125), ('Quiet Hour', 100)]:
    beat = array.array('h', (round(26000 * math.exp(-n / 3000) * math.sin(360 * (1 - math.exp(-n / 900)) * .16))
                             for n in range(44100 * 60 // bpm))).tobytes()
    with wave.open(f'{sys.argv[1]}/{name}.wav', 'wb') as out:
        out.setparams((1, 2, 44100, 0, 'NONE', ''))
        out.writeframes(beat * 60)
PYTHON

open "$app"
reads "Add music" 40 || { shot nothing; result "the window opens" NO; exit 1; }
sleep 1

echo "== Without any music"
press "New playlist"
shot typing-without-music
keys "Before"
code $RETURN
check "a playlist can be made before there is music" "Before"

echo "== Music"
press "Add music"
reads "music to analyse" 20
script 'tell application "System Events" to keystroke "g" using {command down, shift down}' > /dev/null
sleep 2
keys "$desk"
sleep 1
for _ in 1 2 3; do
    code $RETURN
    sleep 1.5
    [[ $(hand words) == *"music to analyse"* ]] || break
done
# The empty playlist is still open. Its button goes to the songs, and in the app of 25 December there is none.
reads "Set" 20
shot empty
if press "Go to All music"; then result "an empty playlist leads to the songs" yes; else result "an empty playlist leads to the songs" NO; press "All music"; fi
reads "3 songs" 40 && result "a folder of music is added" yes || { shot no-music; result "a folder of music is added" "NO. $(hand words)"; exit 1; }

echo "== The mouse, a name and Return"
press "New playlist"
shot typing
keys "Mouse"
shot typed
code $RETURN
shot made
check "New playlist in the sidebar, a name and Return" "Mouse"

echo "== The mouse, a name and a click elsewhere"
press "New playlist"
keys "Elsewhere"
press "Playlists"
check "New playlist in the sidebar, a name and a click elsewhere" "Elsewhere"

echo "== Command-N"
script 'tell application "System Events" to keystroke "n" using command down' > /dev/null
sleep 0.5
keys "Command"
code $RETURN
check "Command-N, a name and Return" "Command"

echo "== A song in the hand"
press "All music"
sleep 1
read -r wx wy ww wh <<< "$(python3 - <<'PYTHON'
import subprocess
said = subprocess.run(['osascript', '-e', 'tell application "System Events" to tell process "Decks" to get {position, size} of window 1'], capture_output=True, text=True).stdout
print(*[part.strip() for part in said.split(',')])
PYTHON
)"
echo "Window: $wx $wy $ww $wh"
song=$(hand where "Paper Moon") goal=$(hand where "Mouse")
echo "Song at $song, playlist at $goal"
"$TMPDIR/hand" drag $((${song% *} - wx)) $((${song#* } - wy)) $((${goal% *} - wx)) $((${goal#* } - wy))
sleep 1
shot carried
check "a song in the hand goes into a playlist" "Mouse" songs

echo "== The + next to a song"
# The three buttons stand at the right end of the row, and only while the mouse is there. The line in the menu is the
# lowest one in the right half: the sidebar has the same words.
plus() {
    local menu
    code $ESCAPE
    "$TMPDIR/hand" press $((ww - 35)) $((${song#* } - wy + 9))
    sleep 0.8
    screencapture -x "$TMPDIR/now.png"
    menu=$("$TMPDIR/hand" lowest "$TMPDIR/now.png" "New playlist" $((wx + ww / 2)) 2> /dev/null | tail -n 1)
    echo "New playlist in the menu: ${menu:0:60}"
    [[ $menu =~ ^[0-9]+\ [0-9]+$ ]] || { shot "no-menu-$1"; return 1; }
    "$TMPDIR/hand" press $((${menu% *} - wx)) $((${menu#* } - wy))
    sleep 0.6
    keys "$1"
    shot "plus-$1"
}
plus Plus && code $RETURN
check "+, New playlist, a name and Return" "Plus" songs
plus Away && press "Playlists"
check "+, New playlist, a name and a click elsewhere" "Away" songs
plus Button && press "Create"
check "+, New playlist, a name and the button" "Button" songs
press "New playlist"
keys "Last"
code $RETURN
check "New playlist in the sidebar once more, after the menus" "Last"

echo "== With the line of the effects open"
press "Effects"
if reads "Reverb" 5; then result "the effects are open" yes; else shot no-effects; result "the effects are open" NO; fi
press "New playlist"
shot typing-with-effects
keys "Wet"
code $RETURN
check "New playlist in the sidebar with the effects open" "Wet"
press "All music"
if reads "3 songs" 5; then result "All music opens with the effects open" yes; else shot all-with-effects; result "All music opens with the effects open" NO; fi

script 'tell application "Decks" to quit' > /dev/null
sleep 4
echo "After quitting: $(saved)"
exit $missed
