#!/bin/bash
# What only a real Mac can say about new music: a folder and a song that a hand drags from Finder over the window, and
# the panel that takes folders and songs. The window and its page are the real ones. The program behind them writes down
# what it gets. No Rust is built. For the throwaway Macs of GitHub: drop_on_a_mac.sh PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
to=${1:?Give a folder for the pictures} missed=0
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(uname -s) != Darwin ]]; then
    echo "Only for a throwaway Mac of GitHub. This would take over the screen and the mouse of the computer."
    exit 1
fi
export TMPDIR=${TMPDIR:-/tmp}
work=$(cd "$(mktemp -d "$TMPDIR/drop.XXXXXX")" && pwd -P) && mkdir -p "$to"
app=$work/Drop.app got=$work/got music=$HOME/drop-check
inside=$app/Contents
mkdir -p "$inside/MacOS" "$inside/Resources" "$music/Bought today" "$music/Élan"
touch "$music/Quiet Hour.wav" "$music/Bought today/a.wav" "$music/Élan/b.wav"

within() { perl -e 'alarm shift; exec @ARGV' "$@"; }
script() { within 20 osascript -e "$1" 2>&1; }
result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=New music on a Mac::$1: $2"
        missed=1
    fi
}
hand() {
    screencapture -x "$work/now.png"
    within 30 "$work/hand" "$1" "$work/now.png" "${@:2}" 2> /dev/null | tail -n 1
}

# The page with the pretend program. Only the panel is the one of the Mac.
bash "$here/tests/try.sh" "$inside/Resources/ui" > /dev/null
# WebKit in an app doesn't let a page put something else in the place of its way to the program.
sed -i '' "s|Object.defineProperty(window, 'webkit'|Object.defineProperty(window, 'pretended'|" "$inside/Resources/ui/pretend.js"
sed -i '' "s|window\.webkit?\.messageHandlers|(op === 'choose' ? window.webkit : window.pretended)?.messageHandlers|" "$inside/Resources/ui/bridge.js"
cat > "$work/program.m" <<OBJC
#import <AppKit/AppKit.h>
void decks_run(void);
void decks_interrupt(void) {}
void decks_request(const char *json, const char *folder) {}
void decks_chosen(const char *json, const char *const *places, unsigned long count) {
    NSMutableString *text = [NSMutableString stringWithFormat:@"%s %lu\n", json ? "panel" : "dropped", count];
    for (unsigned long n = 0; n < count; n++) [text appendFormat:@"%s\n", places[n]];
    [text writeToFile:@"$got" atomically:YES encoding:NSUTF8StringEncoding error:nil];
}
int main(void) { decks_run(); }
OBJC
xcrun clang -fobjc-arc -fblocks -Wall -Wno-undeclared-selector -Werror -o "$inside/MacOS/Decks" \
    "$here/native/window.m" "$here/native/drop.m" "$work/program.m" -framework AppKit -framework WebKit || exit 1
sed 's/dj-decks.prep/dj-decks.drop/' "$here/native/Info.plist" > "$inside/Info.plist"
swiftc -o "$work/hand" "$here/tests/hand.swift" || exit 1
cat > "$work/drag.swift" <<'SWIFT'
// Takes what lies at one point to another one, holds it there, and lets it go.
import CoreGraphics
import Foundation
let n = CommandLine.arguments.dropFirst().compactMap { Double($0) }
func post(_ kind: CGEventType, _ part: Double) {
    let at = CGPoint(x: n[0] + (n[2] - n[0]) * part, y: n[1] + (n[3] - n[1]) * part)
    CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
}
post(.mouseMoved, 0); usleep(200_000)
post(.leftMouseDown, 0); usleep(400_000)
for step in 1...40 { post(.leftMouseDragged, Double(step) / 40); usleep(25_000) }
for _ in 0..<30 { post(.leftMouseDragged, 1); usleep(100_000) }
post(.leftMouseUp, 1)
SWIFT
swiftc -o "$work/drag" "$work/drag.swift" || exit 1

open "$app"
for _ in $(seq 20); do [[ $(hand words) == *"Add music"* ]] && break; sleep 1; done

# Drags one thing of the Finder window to the middle of the songs, and looks at the window while the hand holds it.
drop() {
    local name=$1 want=$2 what=$3 from target
    rm -f "$got"
    open "$music"
    sleep 2
    script 'tell application "Finder" to set current view of front window to icon view' > /dev/null
    script 'tell application "Finder" to set bounds of front window to {20, 60, 520, 330}' > /dev/null
    sleep 2
    from=$(hand where "$name")
    target=$(hand where "Search title")
    echo "From $from to $target"
    if [[ ! $from =~ ^[0-9]+\ [0-9]+$ || ! $target =~ ^[0-9]+\ [0-9]+$ ]]; then
        cp "$work/now.png" "$to/drop-not-found.png"
        result "$what" "NOT TRIED, not found on the screen: $(hand words)"
        return
    fi
    # shellcheck disable=SC2086
    "$work/drag" $from $target &
    sleep 3
    screencapture -x "$to/drop-held.png"
    [[ $(within 30 "$work/hand" words "$to/drop-held.png" 2> /dev/null) == *"Drop it to add"* ]] && held=yes || held="NO, see drop-held.png"
    wait
    sleep 1
    if [[ $(cat "$got" 2> /dev/null) == "dropped 1"$'\n'"$want" ]]; then result "$what" yes; else result "$what" "NO: $(cat "$got" 2>&1)"; fi
    result "the window says so while the hand holds it" "$held"
}
drop "Quiet Hour" "$music/Quiet Hour.wav" "a song from Finder is dropped on the window"
drop "Bought today" "$music/Bought today" "a folder from Finder is dropped on the window"
[[ $(hand words) == *"Drop it to add"* ]] && result "the window is free again" "NO" || result "the window is free again" yes

# On GitHub's Intel Macs with macOS 26, making an NSOpenPanel waits for the panel service of macOS itself, from 15 seconds to
# more than 120, and it is the same however the page asks for it (run 51730658816). On Apple Silicon it takes about a
# second. window_on_a_mac.sh looks at that one in the packed app.
if [[ $(uname -m) == x86_64 && $(sw_vers -productVersion) == 26* ]]; then
    echo "NOT TRIED: the panel. macOS 26 on this Intel Mac takes minutes to open one."
    pkill -f "^$app/Contents/MacOS/Decks"
    exit $missed
fi
echo "== The panel"
script 'tell application "Finder" to close every window' > /dev/null
open "$app"
sleep 1
rm -f "$got"
hand click "Add music"
from=$SECONDS opens=NO
while ((SECONDS - from < 30)); do
    sleep 1
    [[ $(hand words) == *"music to analyse"* ]] && opens="yes, after $((SECONDS - from)) seconds" && break
done
result "the panel opens" "$opens"
script 'tell application "System Events" to keystroke "g" using {command down, shift down}'
sleep 2
script "tell application \"System Events\" to keystroke \"$music/Bought today\""
sleep 1
for _ in 1 2 3; do
    script 'tell application "System Events" to key code 36'
    sleep 2
    [[ -e $got ]] && break
done
screencapture -x "$to/drop-panel.png"
# All of the open folder, or the one that is chosen in it.
said=$(cat "$got" 2> /dev/null)
if [[ $said == "panel 1"$'\n'"$music/Bought today"* ]]; then result "the panel gives a folder" yes; else result "the panel gives a folder" "NO: $said"; fi

pkill -f "^$app/Contents/MacOS/Decks"
exit $missed
