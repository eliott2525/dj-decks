#!/bin/bash
# What only a Mac can answer, for the throwaway Macs of GitHub. Everything that is played is silence.
#   on_a_mac.sh declarations         compares coreaudio.h with the real SDK
#   on_a_mac.sh sound DECKS.app      opens the sound outputs, first those of the machine and then a virtual one
#   on_a_mac.sh window DECKS.app DIR starts the app, takes pictures into DIR and quits
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)

# Runs a command for at most this many seconds. macOS has no `timeout`.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }

declarations() {
    xcrun clang -fsyntax-only -Wall -Werror -std=c11 -target arm64-apple-macos13.0 "$here/native/sound.c" || return 1
    xcrun clang -fsyntax-only -Wall -Werror -Wno-undeclared-selector -fobjc-arc -target arm64-apple-macos13.0 \
        "$here/native/window.m" || return 1
    # The check itself must notice a mistake.
    sed "s/'dOut'/'dout'/" "$here/native/coreaudio.h" > "$TMPDIR/coreaudio.h"
    cp "$here/native/sound.c" "$TMPDIR/"
    if xcrun clang -fsyntax-only -std=c11 -target arm64-apple-macos13.0 "$TMPDIR/sound.c" 2> "$TMPDIR/said"; then
        echo "A wrong number went unnoticed"
        return 1
    fi
    grep -q kAudioHardwarePropertyDefaultOutputDevice "$TMPDIR/said" || { cat "$TMPDIR/said"; return 1; }
    echo "Every number, layout and function in coreaudio.h is the one of $(xcrun --show-sdk-version)"
}

# Runs the check and says what its numbers are worth.
measure() {
    local said code
    said=$(within 90 "$1/Contents/MacOS/Decks" --sound-check 2>&1)
    code=$?
    echo "$said"
    local real virtual own="a real CoreAudio device"
    real=$(grep ' callbacks in ' <<< "$said" | grep -cv '\[virt')
    virtual=$(grep ' callbacks in ' <<< "$said" | grep -c '\[virt')
    # It says that it is built in, but there is no loudspeaker behind it.
    [[ $(sysctl -n hw.model) == VirtualMac* ]] && own="the CoreAudio device of a virtual Mac, with Apple's driver"
    if ((real > 0)); then echo "RESULT: callbacks counted on $own: $real"; fi
    if ((virtual > 0)); then echo "RESULT: callbacks counted on a virtual device: $virtual"; fi
    if ((real + virtual == 0)); then echo "RESULT: nothing measured"; fi
    return $code
}

sound() {
    echo "== The outputs that macOS shows"
    system_profiler SPAudioDataType
    echo "== The machine as it is"
    measure "$1"
    local first=$?
    echo "exit code $first"
    # Only as a test tool on this machine: 16 channels, so the headphones get outputs of their own.
    echo "== With a virtual output"
    if within 150 env HOMEBREW_NO_AUTO_UPDATE=1 brew install --cask blackhole-16ch > "$TMPDIR/brew" 2>&1; then
        sudo killall coreaudiod
        sleep 5
    else
        tail -20 "$TMPDIR/brew"
        echo "The virtual output could not be installed"
    fi
    measure "$1"
    local second=$?
    echo "exit code $second"
    if ((second == 2)); then
        echo "RESULT: this machine has no output at all, so the sound output was never opened"
        return 0
    fi
    ((first != 1 && second == 0))
}

# Whether the app has a window on the screen, and its number for the picture.
window_number() {
    within 60 swift - <<'SWIFT'
import CoreGraphics
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for window in all where window[kCGWindowOwnerName as String] as? String == "Decks" && window[kCGWindowLayer as String] as? Int == 0 {
    print(window[kCGWindowNumber as String] as? Int ?? 0)
    break
}
SWIFT
}

# A click at a place in the window, as a hand makes it. The page doesn't show its buttons to System Events here.
click() {
    within 60 swift - "$@" <<'SWIFT'
import CoreGraphics
import Foundation
let n = CommandLine.arguments.dropFirst().compactMap { Double($0) }
let all = CGWindowListCopyWindowInfo([.optionIncludingWindow], CGWindowID(n[0])) as? [[String: Any]] ?? []
guard let box = all.first?[kCGWindowBounds as String] as? [String: Double] else { print("no window"); exit(1) }
let at = CGPoint(x: box["X"]! + n[1], y: box["Y"]! + n[2])
for kind in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
    CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(80_000)
}
print("clicked at \(at)")
SWIFT
}

# What the sound unit of macOS writes down about the devices that the running app opens.
opened() {
    log show --last "$1" --style compact --predicate "processID == $(pgrep -x Decks) AND category == 'AUHAL'" 2> /dev/null |
        grep -E 'IsDeviceUsable|connecting device|Start|Stop' | cut -c1-200 | tail -12
}

# Makes the virtual output the one of the system, as the owner does in the settings.
choose_virtual() {
    within 60 swift - <<'SWIFT'
import CoreAudio
var at = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
    mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
var uid = "BlackHole16ch_UID" as CFString
var id = AudioDeviceID(0)
var size = UInt32(MemoryLayout<AudioDeviceID>.size)
let system = AudioObjectID(kAudioObjectSystemObject)
AudioObjectGetPropertyData(system, &at, UInt32(MemoryLayout<CFString>.size), &uid, &size, &id)
at.mSelector = kAudioHardwarePropertyDefaultOutputDevice
print(id == 0 ? "no virtual output" : "device \(id), error \(AudioObjectSetPropertyData(system, &at, 0, nil, size, &id))")
SWIFT
}

alive() { pgrep -x Decks > /dev/null; }

window() {
    local app=$1 to=$2 number said failed=0
    mkdir -p "$to"
    open "$app" || return 1
    sleep 8
    alive || { echo "FAILED: the app isn't running after 8 seconds"; failed=1; }
    number=$(window_number)
    if [[ -n $number ]]; then
        echo "The app runs and has a window"
        screencapture -x -o -l "$number" "$to/prepare.png" || echo "NOT DONE: no picture of the window"
    else
        echo "FAILED: the app has no window"
        failed=1
    fi
    screencapture -x "$to/screen.png" || echo "NOT DONE: no picture of the screen"
    # The middle of the Mix button in the smallest screen of these machines. Look at the picture when it moves.
    said=$(click "$number" 648 55 2>&1)
    echo "Mix button: $said"
    sleep 5
    alive || { echo "FAILED: the app stopped after pressing Mix"; failed=1; }
    screencapture -x -o -l "$number" "$to/mix.png" || echo "NOT DONE: no picture of Mix"
    said=$(opened 15s)
    if [[ -n $said ]]; then
        echo "The app opened the sound output:"
        echo "$said"
        echo "The system takes another output: $(choose_virtual 2>&1)"
        sleep 3
        screencapture -x -o -l "$number" "$to/moved.png"
        opened 6s
        echo "The sound service of macOS stops and starts again"
        sudo killall coreaudiod
        sleep 10
        alive || { echo "FAILED: the app stopped with the sound service"; failed=1; }
        screencapture -x -o -l "$number" "$to/again.png"
        opened 11s
    else
        echo "NOT DONE: the app didn't open the sound output. See the pictures"
    fi
    log show --last 2m --style compact --predicate 'process == "Decks"' > "$to/log.txt"
    log show --last 3m --style compact --predicate 'process == "tccd" AND eventMessage CONTAINS "Microphone"' > "$to/microphone.txt"
    echo "Lines about the microphone from the guard of macOS: $(grep -c kTCCServiceMicrophone "$to/microphone.txt")"
    within 20 osascript -e 'tell application "Decks" to quit' || echo "NOT DONE: macOS didn't pass on the wish to quit"
    for _ in $(seq 20); do alive || break; sleep 0.5; done
    if alive; then
        echo "FAILED: the app was still running 10 seconds after the wish to quit"
        failed=1
        sample Decks 1 -file "$to/hanging.txt" > /dev/null 2>&1
        pkill -x Decks
    else
        echo "The app has quit"
    fi
    sleep 3
    local reports
    reports=$(find ~/Library/Logs/DiagnosticReports /Library/Logs/DiagnosticReports -iname 'Decks*' 2> /dev/null)
    if [[ -n $reports ]]; then
        echo "FAILED: crash reports"
        while read -r report; do cp "$report" "$to/"; head -c 6000 "$report"; done <<< "$reports"
        failed=1
    else
        echo "No crash report"
    fi
    return $failed
}

"$@"
