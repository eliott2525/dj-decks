#!/bin/bash
# The new window on a real Mac, for the throwaway Macs of GitHub: the app starts, takes a folder of calculated sound
# through the Mac's own panel, and plays a song on a deck. WebKit loses its page meanwhile and starts it again. Then the
# app quits and still has its songs. Everything is read from the screen and clicked as a person does.
#   window_on_a_mac.sh DECKS.app PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
app=$1 to=$2 desk=$HOME/window-check missed=0

# It takes over a whole Mac, so nobody can start it by accident on a Mac that is used.
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(uname -s) != Darwin ]]; then
    echo "Only for a throwaway Mac of GitHub. This would take over the screen, the mouse and the sound of the computer."
    exit 1
fi
mkdir -p "$to" "$desk/music/Set"
export TMPDIR=${TMPDIR:-/tmp}

# Runs a command for at most this many seconds. macOS has no `timeout`.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
alive() { pgrep -x Decks > /dev/null; }
shot() { screencapture -x "$to/$1.png" || echo "NOT DONE: no picture $1"; }
script() { within 20 osascript -e "$1" 2>&1; }

# One line for each thing that the app must do.
result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=The new window on a Mac::$1: $2"
        missed=1
    fi
}

end() {
    shot end
    log show --last 6m --style compact --predicate 'process == "Decks"' > "$to/log.txt" 2>&1
    local reports
    reports=$(find ~/Library/Logs/DiagnosticReports /Library/Logs/DiagnosticReports -iname 'Decks*' 2> /dev/null)
    if [[ -n $reports ]]; then
        while read -r report; do cp "$report" "$to/"; head -c 4000 "$report"; done <<< "$reports"
        result "it never crashed" "NO, see the reports"
    else
        result "it never crashed" yes
    fi
    pkill -f "^$app/Contents/MacOS/Decks"
    exit $missed
}
# Nothing after this can be tried.
stop() {
    result "$1" "NO. On the screen: $(words)"
    end
}

# Takes a picture of the screen and gives the last line that `hand` says about it.
hand() {
    screencapture -x "$TMPDIR/now.png"
    within 30 "$TMPDIR/hand" "$1" "$TMPDIR/now.png" "${@:2}" 2> /dev/null | tail -n 1
}
words() { hand words; }

# Whether the window says this within so many looks.
reads() {
    for _ in $(seq "${2:-15}"); do
        [[ $(words) == *"$1"* ]] && return
        sleep 1
    done
    return 1
}

# Clicks on this text, or clicks twice.
press() {
    local said
    for _ in 1 2 3 4; do
        said=$(hand "${2:-click}" "$1")
        [[ $said == clicked* ]] && { echo "$said"; sleep 1; return; }
        if [[ $said =~ ^at\ ([0-9]+)\ ([0-9]+)$ ]]; then
            local at="{${BASH_REMATCH[1]}, ${BASH_REMATCH[2]}}"
            script "tell application \"System Events\" to click at $at" && [[ ${2:-} != double ]] && return
        fi
        sleep 1
    done
    echo "Not clicked: $1, $said"
    return 1
}

# How much of two pictures of the screen is different, in thousandths.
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
# Whether something moves on the screen: a waveform that plays does.
moves() {
    screencapture -x "$TMPDIR/one.png"
    sleep 1
    screencapture -x "$TMPDIR/two.png"
    local share
    share=$(changed "$TMPDIR/one.png" "$TMPDIR/two.png")
    echo "Changed within a second: ${share:-nothing} thousandths of the screen"
    ((${share:-0} >= 5))
}

swiftc -o "$TMPDIR/hand" "$here/tests/hand.swift" || exit 1
# Four minutes of kicks at 120 BPM, a second long song for the mix, and a short one.
python3 -B - "$desk/music/Set" <<'PYTHON' || exit 1
import array, math, sys, wave
for name, seconds, bpm in [('Long Night', 240, 120), ('Paper Moon', 120, 125), ('Quiet Hour', 20, 100)]:
    beat = array.array('h', (round(26000 * math.exp(-n / 3000) * math.sin(360 * (1 - math.exp(-n / 900)) * .16))
                             for n in range(44100 * 60 // bpm))).tobytes()
    with wave.open(f'{sys.argv[1]}/{name}.wav', 'wb') as out:
        out.setparams((1, 2, 44100, 0, 'NONE', ''))
        out.writeframes(beat * (seconds * bpm // 60))
PYTHON
sums() { (cd "$desk/music" && find . -type f -exec shasum -a 256 {} + | sort); }
before=$(sums)

echo "== The app starts"
open "$app" || stop "macOS opens the app"
reads "Add music" 30 || stop "the window opens"
result "the window opens" yes
shot start

echo "== A folder"
press "Add music"
# Nothing touches the mouse or the keys until the panel stands there. On a Mac with Intel and macOS 26 it came only with the
# next movement of the mouse (run 51729649522), and typing hid that.
from=$SECONDS
if reads "music to analyse" 20; then
    result "the panel for folders comes by itself" "yes, seen after $((SECONDS - from)) seconds"
else
    shot no-panel
    result "the panel for folders comes by itself" "NO, not in $((SECONDS - from)) seconds"
fi
script 'tell application "System Events" to keystroke "g" using {command down, shift down}'
sleep 2
script "tell application \"System Events\" to keystroke \"$desk/music\""
sleep 1
for _ in 1 2 3; do
    script 'tell application "System Events" to key code 36'
    sleep 2
    [[ $(words) == *"music to analyse"* ]] || break
done
reads "Long Night" 90 || stop "a folder of music is added"
reads "3 songs" 40 || stop "all 3 songs are there"
result "a folder of music is added" yes
shot songs

echo "== A deck"
press "Long Night" double || stop "a song can be clicked"
# Its name stands on the deck and in the list. The app still listens to the songs meanwhile.
for _ in $(seq 20); do
    [[ $(words | grep -o "Long Night" | wc -l) -ge 2 ]] && loaded=yes && break
    sleep 1
done
[[ ${loaded:-} ]] || stop "a song comes onto a deck"
result "a song comes onto a deck" yes
# What it finds appears in the window, and only the deck may move there now.
for _ in $(seq 60); do
    [[ $(words) =~ (Listening|Preparing|songs?\ left) ]] || break
    sleep 1
done
moves && stop "nothing moves before Play"
script 'tell application "System Events" to key code 49'
sleep 1
if moves; then result "the deck plays" yes; else stop "the deck plays"; fi
shot playing

echo "== WebKit loses the page while the deck plays"
pkill -9 -f com.apple.WebKit.WebContent
sleep 3
shot again
alive || stop "the app goes on without its page"
if reads "Long Night" 10 && moves; then
    result "the page comes back, and the deck still plays" yes
else
    result "the page comes back, and the deck still plays" "NO, see again.png"
fi

echo "== The app quits and opens again"
script 'tell application "Decks" to quit'
for _ in $(seq 20); do alive || break; sleep 0.5; done
if alive; then stop "it quits within 10 seconds"; fi
result "it quits within 10 seconds" yes
if [[ $before == "$(sums)" ]]; then result "the music files are the same" yes; else result "the music files are the same" NO; fi
sleep 2
open "$app"
if reads "3 songs" 20; then result "the songs are there again" yes; else result "the songs are there again" "NO. $(words)"; fi
shot opened-again
script 'tell application "Decks" to quit'
end
