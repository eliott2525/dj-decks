#!/bin/bash
# What only a Mac can answer, for the throwaway Macs of GitHub. Everything that is played is silence.
#   on_a_mac.sh declarations         compares coreaudio.h with the real SDK
#   on_a_mac.sh sound DECKS.app      opens the sound outputs, first those of the machine and then a virtual one
#   on_a_mac.sh window DECKS.app DIR starts the app, takes pictures into DIR and quits
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)

# Everything except `declarations` takes over a whole Mac, so nobody can start it by accident on a Mac that is used.
disposable() {
    [[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(uname -s) == Darwin ]] && return
    echo "Only for a throwaway Mac of GitHub. This would take over the screen, the mouse and the sound of the computer."
    exit 1
}

# Runs a command for at most this many seconds. macOS has no `timeout`.
within() { perl -e 'alarm shift; exec @ARGV' "$@"; }

declarations() {
    xcrun clang -fsyntax-only -Wall -Werror -std=c11 -target arm64-apple-macos13.0 "$here/native/sound.c" || return 1
    xcrun clang -fsyntax-only -Wall -Werror -Wno-undeclared-selector -fobjc-arc -target arm64-apple-macos13.0 \
        "$here/native/window.m" || return 1
    xcrun clang -fsyntax-only -Wall -Werror -fobjc-arc -target arm64-apple-macos13.0 "$here/native/drop.m" || return 1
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
    disposable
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
    # Without any output nothing was tried. That says nothing about the app, and it isn't a pass either.
    if ((second == 2)); then
        result "the sound outputs run" "NOT TRIED, this machine has none"
    elif (((first != 0 && first != 2) || second != 0)); then
        result "the sound outputs run" "NO, see the lines above"
    else
        result "the sound outputs run" yes
    fi
    return $missed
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

# How much of two pictures is different, in percent.
changed() {
    within 60 swift - "$@" <<'SWIFT'
import AppKit
let pictures = CommandLine.arguments.dropFirst().map { path -> [UInt32] in
    guard let image = NSImage(contentsOfFile: path)?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return [] }
    var pixels = [UInt32](repeating: 0, count: 600 * 400)
    let space = CGColorSpaceCreateDeviceRGB(), kind = CGImageAlphaInfo.noneSkipLast.rawValue
    CGContext(data: &pixels, width: 600, height: 400, bitsPerComponent: 8, bytesPerRow: 2400, space: space, bitmapInfo: kind)?
        .draw(image, in: CGRect(x: 0, y: 0, width: 600, height: 400))
    return pixels
}
guard pictures.count == 2, !pictures[0].isEmpty, !pictures[1].isEmpty else { print(0); exit(1) }
print(zip(pictures[0], pictures[1]).filter { $0 != $1 }.count * 100 / pictures[0].count)
SWIFT
}

# The output that the app has open: what macOS keeps the computer awake for, and the device that its sound unit
# connected in the last seconds and didn't leave again. Two sources, because neither is promised by Apple.
output() {
    local app
    app=$(pgrep -x Decks) || return
    pmset -g assertions | grep -B1 "Created for PID: $app\\." | grep -o 'com\.apple\.audio\.[^"]*' | sort -u
    log show --last "$1" --style compact --predicate "processID == $app AND category == 'AUHAL'" 2> /dev/null |
        grep -oE '(dis)?connecting device [0-9]+' | tail -1 | grep '^connecting'
}

# One line per thing that the app must do. Everything except "yes" makes the job fail, also what could not be tried.
missed=0
result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=Decks on a Mac::$1: $2"
        missed=1
    fi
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

# Stops the app that is tested, and no other one with the same name.
stop_app() {
    local how
    for how in TERM KILL; do
        pkill "-$how" -f "^$1/Contents/MacOS/Decks"
        for _ in $(seq 10); do alive || return 0; sleep 0.5; done
    done
    echo "It could not be stopped"
}

window() {
    local app=$1 to=$2 number said on after share other
    local view="the Mix view opened" output="the app opened a sound output"
    local another="it stayed on its output when the system took another one"
    local service="it didn't move to another output when the sound service stopped"
    disposable
    mkdir -p "$to"
    if alive; then
        echo "Decks still ran from an earlier check. It is stopped first, so that this one really starts it"
        stop_app "$app"
        # macOS can refuse to open an app that has only just gone.
        sleep 3
    fi
    # The page only opens an output when it shows Mix, and its own player belongs to another process of WebKit.
    open "$app"
    sleep 8
    number=$(window_number)
    if ! alive; then
        result "the app started" "NO, it isn't running after 8 seconds"
    elif [[ -z $number ]]; then
        result "the app started" "NO, it has no window"
    else
        result "the app started" yes
    fi
    screencapture -x "$to/screen.png"
    if ! alive || [[ -z $number ]]; then
        for name in "$view" "$output" "$another" "$service"; do result "$name" "NOT TRIED, there is no window"; done
    else
        screencapture -x -o -l "$number" "$to/prepare.png"
        # The middle of the Mix button in the smallest screen of these machines. Look at the picture when it moves.
        echo "Mix button: $(click "$number" 648 55 2>&1)"
        sleep 5
        screencapture -x -o -l "$number" "$to/mix.png"
        share=$(changed "$to/prepare.png" "$to/mix.png")
        on=$(output 15s)
        echo "Part of the window that changed: $share%"
        echo "Open: ${on:-no output}"
        # The panel with the decks is much larger than anything else that a click there can change.
        if ((${share:-0} >= 15)); then result "$view" yes; else result "$view" "NO, see mix.png"; fi
        if [[ -n $on ]]; then
            result "$output" yes
            ((${share:-0} >= 15)) && echo "Mix switch: pressed"
        else
            result "$output" "NO, see mix.png"
        fi
        if [[ -z $on ]]; then
            for name in "$another" "$service"; do result "$name" "NOT TRIED, no output was open"; done
        else
            said=$(choose_virtual 2>&1)
            echo "The system takes another output: $said"
            sleep 3
            screencapture -x -o -l "$number" "$to/moved.png"
            after=$(output 6s)
            echo "Open: ${after:-no output}"
            other=$(grep -o 'device [0-9]*, error 0' <<< "$said" | grep -o '^device [0-9]*')
            if [[ -z $other ]]; then
                result "$another" "NOT TRIED, there is no second output"
            elif [[ $on == *BlackHole* || $on == *"connecting $other" ]]; then
                result "$another" "NOT TRIED, that was the output already"
            elif [[ $after == *BlackHole* || $after == *"connecting $other" ]]; then
                result "$another" "NO, it moved to it, see moved.png"
            # The lines of the first output are too old by now. What keeps the computer awake has its name all the time.
            elif [[ $on != com.apple.audio.* ]]; then
                result "$another" "NOT TRIED, macOS doesn't say which output is open"
            elif [[ ${after%%$'\n'*} == "${on%%$'\n'*}" ]]; then
                result "$another" yes
            else
                result "$another" "NO, it is closed, see moved.png"
            fi
            sudo killall coreaudiod
            sleep 10
            screencapture -x -o -l "$number" "$to/again.png"
            after=$(output 10s)
            echo "Open: ${after:-no output}"
            if ! alive; then
                result "$service" "NO, the app stopped with it"
            elif [[ $on != *BlackHole* && $after == *BlackHole* || -n $other && $after == *"connecting $other" ]]; then
                result "$service" "NO, it moved, see again.png"
            elif [[ -n $after ]]; then
                result "$service" "yes, it opened the same one again"
            else
                result "$service" "yes, it waits for a choice, see again.png"
            fi
        fi
    fi
    log show --last 2m --style compact --predicate 'process == "Decks"' > "$to/log.txt"
    log show --last 3m --style compact --predicate 'process == "tccd" AND eventMessage CONTAINS "Microphone"' > "$to/microphone.txt"
    echo "Lines about the microphone from the guard of macOS: $(grep -c kTCCServiceMicrophone "$to/microphone.txt")"
    if alive; then
        within 20 osascript -e 'tell application "Decks" to quit'
        for _ in $(seq 20); do alive || break; sleep 0.5; done
        if alive; then
            result "it quit" "NO, it was still running after 10 seconds"
            sample Decks 1 -file "$to/hanging.txt" > /dev/null 2>&1
            stop_app "$app"
        else
            result "it quit" yes
        fi
    else
        result "it quit" "NOT TRIED, it wasn't running any more"
    fi
    sleep 3
    local reports
    reports=$(find ~/Library/Logs/DiagnosticReports /Library/Logs/DiagnosticReports -iname 'Decks*' 2> /dev/null)
    if [[ -n $reports ]]; then
        while read -r report; do cp "$report" "$to/"; head -c 6000 "$report"; done <<< "$reports"
        result "it never crashed" "NO, see the reports"
    else
        result "it never crashed" yes
    fi
    return $missed
}

"$@"
