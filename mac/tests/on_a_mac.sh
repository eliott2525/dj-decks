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

press_mix() {
    within 60 osascript <<'APPLE'
tell application "System Events" to tell process "Decks"
    set seen to {}
    repeat with e in (entire contents of window 1)
        try
            set what to role of e
            if what is in {"AXButton", "AXRadioButton", "AXCheckBox", "AXTab"} then
                set called to {name of e, title of e, description of e}
                set end of seen to what & " " & (item 1 of called as text) & "/" & (item 3 of called as text)
                if called contains "Mix" then
                    perform action "AXPress" of e
                    return "pressed " & what
                end if
            end if
        end try
    end repeat
end tell
set text item delimiters to ", "
return "no Mix switch among: " & (seen as text)
APPLE
}

# Everything that can be read in the window.
words() {
    within 60 osascript <<'APPLE'
tell application "System Events" to tell process "Decks"
    set seen to {}
    repeat with e in (entire contents of window 1)
        try
            if role of e is in {"AXStaticText", "AXPopUpButton"} then set end of seen to (value of e) as text
        end try
    end repeat
end tell
set text item delimiters to " | "
return seen as text
APPLE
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
    # The page needs a moment before it can be read from outside.
    for _ in 1 2 3; do
        said=$(press_mix 2>&1)
        [[ $said == pressed* ]] && break
        sleep 4
    done
    echo "Mix switch: $said"
    if [[ $said == pressed* ]]; then
        sleep 5
        alive || { echo "FAILED: the app stopped after pressing Mix"; failed=1; }
        screencapture -x -o -l "$number" "$to/mix.png" || echo "NOT DONE: no picture of Mix"
        echo "In the window: $(words 2>&1)"
        echo "The system takes another output: $(choose_virtual 2>&1)"
        sleep 3
        echo "In the window: $(words 2>&1)"
        screencapture -x -o -l "$number" "$to/moved.png"
        echo "The sound service of macOS stops and starts again"
        sudo killall coreaudiod
        sleep 10
        alive || { echo "FAILED: the app stopped with the sound service"; failed=1; }
        echo "In the window: $(words 2>&1)"
        screencapture -x -o -l "$number" "$to/again.png"
    else
        echo "NOT DONE: Mix was not opened, so the app itself never opened the sound output here"
        log show --last 2m --style compact --predicate 'process == "Decks" OR process CONTAINS "WebKit"' > "$to/log.txt"
    fi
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
