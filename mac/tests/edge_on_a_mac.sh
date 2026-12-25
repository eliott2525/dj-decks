#!/bin/bash
# What only a real Mac can say about the window itself: the three buttons in the sidebar, the top edge that moves the
# window, the menu, the smallest size, and the screen that is there again after a restart. The page is the real one with
# the pretend program, so nothing in Rust is built. For the throwaway Macs of GitHub: edge_on_a_mac.sh PICTURES
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
to=${1:?Give a folder for the pictures} missed=0
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(uname -s) != Darwin ]]; then
    echo "Only for a throwaway Mac of GitHub. This would take over the screen and the mouse of the computer."
    exit 1
fi
export TMPDIR=${TMPDIR:-/tmp}
work=$(mktemp -d "$TMPDIR/edge.XXXXXX") && mkdir -p "$to"
app=$work/Edge.app
inside=$app/Contents said=$work/said.json
mkdir -p "$inside/MacOS" "$inside/Resources"

# The page says ten times a second what it knows, through the real way to the program.
bash "$here/tests/try.sh" "$inside/Resources/ui" > /dev/null
# WebKit in an app doesn't let a page put something else in the place of its way to the program.
sed -i '' "s|Object.defineProperty(window, 'webkit'|Object.defineProperty(window, 'pretended'|" "$inside/Resources/ui/pretend.js"
sed -i '' 's|window\.webkit?\.|(window.pretended ?? window.webkit)?.|' "$inside/Resources/ui/"{bridge,window}.js
cat > "$inside/Resources/ui/report.js" <<'JS'
const out = window.webkit.messageHandlers.library, middle = one => {
  const box = one.getBoundingClientRect()
  return [Math.round(box.x + box.width / 2), Math.round(box.y + box.height / 2)]
}
let presses = 0, frames = 0, since = performance.now(), rate = 0, begun = false
requestAnimationFrame(function count() { frames++; requestAnimationFrame(count) })
setInterval(() => {
  rate = Math.round(frames * 1000 / (performance.now() - since))
  frames = 0
  since = performance.now()
}, 1000)
// Both decks play, as on a real evening.
async function begin() {
  begun = true
  for (const n of [0, 1]) await app.load(n, String(20 + n))
  for (const n of [0, 1]) app.press(n, 'play')
}
addEventListener('pointerdown', () => { presses++ }, true)
const seen_ = []
for (const kind of ['pointerdown', 'pointerup', 'pointermove', 'pointercancel', 'mousedown', 'mouseup', 'click', 'dragstart', 'blur', 'focus'])
  addEventListener(kind, e => {
    if (kind === 'pointermove' && e.button < 0) return
    seen_.push([Math.round(performance.now()), kind, 'button', e.button, 'buttons', e.buttons, e.clientX, e.clientY, e.target.className ?? '', e.metaKey ? 'cmd' : ''].join(' '))
    if (seen_.length > 24) seen_.shift()
  }, true)
setInterval(() => {
  if (!window.pretend || typeof app === 'undefined' || !app.ready) return
  if (!begun) begin()
  const at = {}
  for (const one of document.querySelectorAll('#screens button, #lists .item')) at[one.textContent.trim().replace(/[\d,]+$/, '')] = middle(one)
  // The first one that is all on the screen. In the document the rows can stand in any order.
  const list = document.getElementById('list').getBoundingClientRect(), seen = Array.from(document.querySelectorAll('.row'), row => [row, row.getBoundingClientRect()])
    .filter(([, box]) => box.top >= list.top && box.bottom <= list.bottom).sort(([, a], [, b]) => a.top - b.top)
  if (seen.length) at.song = middle(seen[0][0])
  out.postMessage(JSON.stringify({ view: app.view, open: app.open, size: [innerWidth, innerHeight], presses, at, rate,
    playing: [0, 1].filter(n => app.moving(n)).length,
    lists: app.playlists.map(one => [one.name, one.ids.length]), carrying: document.body.classList.contains('carrying'),
    typing: document.activeElement.matches('input'), log: seen_, inert: document.body.inert, shell: pretend.shell }))
}, 100)
JS
sed -i '' 's|<script src="pretend.js">|<script src="report.js"></script>&|' "$inside/Resources/ui/index.html"
cat > "$work/program.m" <<OBJC
#import <AppKit/AppKit.h>
void decks_run(void);
void decks_interrupt(void) {}
void decks_request(const char *json, const char *folder) {
    [[NSString stringWithUTF8String:json] writeToFile:@"$said" atomically:YES encoding:NSUTF8StringEncoding error:nil];
}
void decks_chosen(const char *json, const char *const *places, unsigned long count) {}
static void note(NSString *text) {
    FILE *file = fopen("$work/events", "a");
    fprintf(file, "%.3f %s\n", NSProcessInfo.processInfo.systemUptime, text.UTF8String);
    fclose(file);
}
int main(void) {
    NSEventMask kinds = NSEventMaskLeftMouseDown | NSEventMaskLeftMouseUp | NSEventMaskRightMouseDown;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        [NSEvent addLocalMonitorForEventsMatchingMask:kinds handler:^NSEvent *(NSEvent *event) {
            NSView *hit = [event.window.contentView.superview hitTest:event.locationInWindow];
            note([NSString stringWithFormat:@"app: type %lu at %@ in %@ key %d active %d hit %@ flags %lx", (unsigned long)event.type,
                NSStringFromPoint(event.locationInWindow), event.window.className, event.window.isKeyWindow, NSApp.isActive, hit.className, (unsigned long)event.modifierFlags]);
            return event;
        }];
        [NSEvent addGlobalMonitorForEventsMatchingMask:kinds handler:^(NSEvent *event) {
            note([NSString stringWithFormat:@"ELSEWHERE: type %lu at %@, front is %@", (unsigned long)event.type,
                NSStringFromPoint(NSEvent.mouseLocation), NSWorkspace.sharedWorkspace.frontmostApplication.localizedName]);
        }];
    });
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        NSWindow *window = NSApp.mainWindow ?: NSApp.windows.firstObject;
        NSMutableString *text = [NSMutableString string];
        for (NSUInteger n = 0; n < 3; n++) {
            NSView *button = [window standardWindowButton:n];
            NSRect box = [button convertRect:button.bounds toView:nil];
            [text appendFormat:@"%.1f %.1f  ", NSMidX(box), window.frame.size.height - NSMidY(box)];
        }
        [text writeToFile:@"$work/buttons" atomically:YES encoding:NSUTF8StringEncoding error:nil];
    });
    decks_run();
}
OBJC
xcrun clang -fobjc-arc -fblocks -Wall -Wno-undeclared-selector -Werror ${EDGE_FLAGS:-} -o "$inside/MacOS/Decks" \
    "$here/native/window.m" "$here/native/drop.m" "$work/program.m" -framework AppKit -framework WebKit || exit 1
sed 's/dj-decks.prep/dj-decks.edge/' "$here/native/Info.plist" > "$inside/Info.plist"
cp "$here/native/Decks.icns" "$inside/Resources/"
codesign --force --sign - "$app"

# A mouse and keys, as a hand uses them. Places are in the window, from its top left.
cat > "$work/hand.swift" <<'SWIFT'
import AppKit
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
if CommandLine.arguments.last == "screen" {
    // As large as it goes, up to 1920 points. A window that fills the screen sticks to its edges.
    let modes = CGDisplayCopyAllDisplayModes(CGMainDisplayID(), nil) as? [CGDisplayMode] ?? []
    if let best = modes.filter({ $0.width <= 1920 && $0.isUsableForDesktopGUI() }).max(by: { $0.width * $0.height < $1.width * $1.height }) {
        var change: CGDisplayConfigRef?
        CGBeginDisplayConfiguration(&change)
        CGConfigureDisplayWithDisplayMode(change, CGMainDisplayID(), best, nil)
        CGCompleteDisplayConfiguration(change, .forSession)
    }
    print("The screen has \(CGDisplayPixelsWide(CGMainDisplayID())) x \(CGDisplayPixelsHigh(CGMainDisplayID())) points")
    exit(0)
}
guard let mine = all.first(where: { $0[kCGWindowOwnerName as String] as? String == "Decks" && $0[kCGWindowLayer as String] as? Int == 0 }),
      let box = mine[kCGWindowBounds as String] as? [String: Double] else { print("no window"); exit(1) }
let words = CommandLine.arguments.dropFirst(), n = words.dropFirst().compactMap { Double($0) }
if n.count < (["click": 2, "double": 2, "drag": 4, "carry": 4, "key": 1][words.first ?? ""] ?? 0) { print("no place in:", words.joined(separator: " ")); exit(1) }
func send(_ kind: CGEventType, _ x: Double, _ y: Double, _ clicks: Int64 = 1) {
    let event = CGEvent(mouseEventSource: nil, mouseType: kind, mouseCursorPosition: CGPoint(x: box["X"]! + x, y: box["Y"]! + y), mouseButton: .left)
    event?.setIntegerValueField(.mouseEventClickState, value: clicks)
    event?.post(tap: .cghidEventTap)
}
switch words.first {
case "window": print(mine[kCGWindowNumber as String]!, Int(box["X"]!), Int(box["Y"]!), Int(box["Width"]!), Int(box["Height"]!))
case "click", "double":
    send(.mouseMoved, n[0], n[1]); usleep(100_000)
    for click in 1...(words.first == "double" ? 2 : 1) {
        send(.leftMouseDown, n[0], n[1], Int64(click)); usleep(60_000)
        send(.leftMouseUp, n[0], n[1], Int64(click)); usleep(60_000)
    }
case "drag", "carry":
    send(.mouseMoved, n[0], n[1]); usleep(100_000)
    let spot = CGPoint(x: box["X"]! + n[0], y: box["Y"]! + n[1])
    print("hand at", spot, "really at", CGEvent(source: nil)?.location ?? .zero, "buttons", CGEventSource.buttonState(.combinedSessionState, button: .left), "uptime", ProcessInfo.processInfo.systemUptime)
    for one in all {
        if let b = one[kCGWindowBounds as String] as? [String: Double], CGRect(x: b["X"]!, y: b["Y"]!, width: b["Width"]!, height: b["Height"]!).contains(spot) {
            print("   there:", one[kCGWindowOwnerName as String] ?? "?", "layer", one[kCGWindowLayer as String] ?? "?", "alpha", one[kCGWindowAlpha as String] ?? "?", b)
        }
    }
    send(.leftMouseDown, n[0], n[1]); usleep(120_000)
    for step in 1...20 {
        send(.leftMouseDragged, n[0] + (n[2] - n[0]) * Double(step) / 20, n[1] + (n[3] - n[1]) * Double(step) / 20)
        usleep(16_000)
    }
    usleep(words.first == "carry" ? 1_500_000 : 150_000)
    send(.leftMouseUp, n[2], n[3])
case "key":
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(n[0]), keyDown: down)
        event?.flags = words.contains("command") ? .maskCommand : []
        event?.post(tap: .cghidEventTap)
        usleep(50_000)
    }
default: exit(2)
}
SWIFT
xcrun swiftc -o "$work/hand" "$work/hand.swift" || exit 1
hand() { "$work/hand" "$@"; }

result() {
    echo "RESULT: $1: $2"
    [[ -n ${GITHUB_STEP_SUMMARY:-} ]] && echo "- $1: **$2**" >> "$GITHUB_STEP_SUMMARY"
    if [[ $2 != yes* ]]; then
        echo "::error title=The window on a Mac::$1: $2"
        missed=1
    fi
}
# The answer to a question about what the page said last, in Python: `s` is all of it.
ask() { python3 -c "import json; s = json.load(open('$said')); print($1)" 2>&1; }
# Whether it becomes true within three seconds.
true_soon() {
    for _ in $(seq 15); do
        [[ $(ask "bool($1)") == True ]] && return
        sleep 0.2
    done
    return 1
}
check() { if true_soon "$2"; then result "$1" yes; else result "$1" "NO: $(ask "{k: s[k] for k in s if k != 'at'}")"; fi; }
at() { ask "'%d %d' % tuple(s['at']['$1'])"; }
shot() { screencapture -x -o -l "$(hand window | cut -d' ' -f1)" "$to/$1.png"; }
bounds() { hand window | cut -d' ' -f2-; }
start() {
    rm -f "$said"
    open "$app"
    for _ in $(seq 40); do [[ $(ask "'size' in s") == True ]] && break; sleep 0.25; done
    sleep 1.5
}
quit() {
    osascript -e 'tell application "Decks" to quit'
    for _ in $(seq 20); do pgrep -x Decks > /dev/null || return 0; sleep 0.25; done
    pkill -x Decks
    return 1
}
# The window goes along with the hand. It starts a few points late, because the page is asked first.
moved() {
    local before after
    before=$(bounds) && hand drag "$2" "$3" $(($2 + 40)) $(($3 + 60)) && sleep 0.6 && after=$(bounds)
    echo "$1: from $before to $after"
    if [[ ${4:-} == still ]]; then [[ $before == "$after" ]]; return; fi
    [[ $(python3 -c "a, b = '$before'.split(), '$after'.split(); print(30 <= int(b[0]) - int(a[0]) <= 40 and 45 <= int(b[1]) - int(a[1]) <= 60 and a[2:] == b[2:])") == True ]]
}

hand screen
sleep 2
start
if [[ $(ask "'size' in s") != True ]]; then
    ask s
    screencapture -x "$to/nothing.png"
    result "the page opens" NO
    exit 1
fi
echo "Window: $(bounds). Page: $(ask "s['size']"). Middles of the three buttons, from the top left: $(cat "$work/buttons" 2>&1)"
check "the page has the whole window, also under the title bar" "s['size'][1] == $(bounds | cut -d' ' -f4)"
check "both decks play" "s['playing'] == 2"
tell() { echo "-- $1: presses $(ask "s['presses']"), Warm-up $(ask "dict(s['lists'])['Warm-up']"), inert $(ask "s['inert']")"; ask "'\n'.join(s['log'])"; tail -6 "$work/events"; }
rate() { sleep 2.2; echo "Pictures a second, $1: $(ask "s['rate']")"; }
rate "two decks"
shot two
if moved "the sidebar" 130 20; then result "the top of the sidebar moves the window" yes; else result "the top of the sidebar moves the window" NO; fi
# Between the sound and the three screens, nothing is there to be pressed.
if moved "the top bar" 1010 12; then result "the empty top bar moves the window" yes; else result "the empty top bar moves the window" NO; fi
tell 'the two moves'
hand click $(at Library)
check "a click on Library in the title bar opens it" "s['view'] == 'music'"
if moved "the button" $(at Library) still; then result "a button in the title bar doesn’t move the window" yes; else result "a button in the title bar doesn’t move the window" NO; fi
tell 'Library and the button'
rate library
shot music
hand key 18 command
check "Command-1 shows one deck" "s['view'] == 'one'"
rate "one deck"
shot one
hand key 45 command
check "Command-N begins a new playlist" "s['typing']"
hand key 53
check "Escape ends it" "not s['typing'] and len(s['lists']) == 6"
tell 'before the song'
hand carry $(at song) $(at Warm-up) &
sleep 1.4 && shot carry && screencapture -x "$to/whole-carry.png"
wait
sleep 0.5; tell "1 as before"
check "a song in the hand of a Mac goes into a playlist" "dict(s['lists'])['Warm-up'] == 41"
title="360 $(at song | cut -d' ' -f2)"
hand click $title; sleep 0.5; tell "2 a click on the title"
hand carry $title $(at Warm-up); sleep 0.6; tell "3 from the title"
hand carry $(at song) $(at Warm-up); sleep 0.6; tell "4 from the middle, nothing beside it"
hand carry $(at song) $(at Warm-up) &
sleep 1.4 && shot carry2
wait; sleep 0.5; tell "5 as before, again"
hand key 6 command
check "Command-Z takes it out again, once" "dict(s['lists'])['Warm-up'] == 40 and dict(s['lists'])['Friday at the Cellar'] == 24"
before=$(bounds)
echo '== a move, and right after it a song'
moved again 130 20; hand carry $(at song) $(at Warm-up); sleep 0.6; tell '6 the first press after a move'
hand carry $(at song) $(at Warm-up); sleep 0.6; tell '7 the second press after a move'
hand double 1010 12
sleep 1.5
echo "A double click: from $before to $(bounds)"
if [[ $before != "$(bounds)" ]]; then result "a double click on the top edge zooms" yes; else result "a double click on the top edge zooms" NO; fi
shot zoomed
if quit; then result "it quits" yes; else result "it quits" NO; fi
start
check "after a restart the same screen is there" "s['view'] == 'one'"
echo "Window after the restart: $(bounds)"
quit
exit $missed
