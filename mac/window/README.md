# The new window

Two decks on top, the music below, and the sidebar over the full height. The app still opens [the old page](../ui/index.html). This one takes its place when it can do the same.

Plain JavaScript and CSS, without a build step. [The messages](../BRIDGE.md) to the program are the same for both pages.

## Try it in a browser

From the folder `mac`:

```bash
bash tests/try.sh /tmp/decks-window
```

Then open `/tmp/decks-window/index.html`. [A pretend program](../tests/pretend.js) answers, with 5,000 invented songs and no sound. Songs 4 to 9 are the awkward ones: no beats, no key, a very long title, a missing file, and two that aren't prepared yet. `?songs=0` starts empty. In a test, `pretend.asks` has every message that the window sent, `pretend.slow` makes the answers late, and `pretend.desk` is the state of the decks.

## Tests

The tests of each part are one file in [tests/page](../tests/page/hand.py), which belongs to the same owner as the part: `songs.py`, `decks.py` and so on. Add yours there. [tests/program](../tests/program/session.py) has those with the real program behind the page, also with what comes out of its pretend sound cards. A new file in either folder runs by itself.

GitHub runs them for a branch with one of these names:

| Push to | What runs | About |
|---|---|---|
| `export-check/page/<part>` | The page with the pretend program, in Chromium and WebKit | 1 minute |
| `export-check/rust/<part>` | The Rust tests | 3 minutes |
| `export-check/window/<part>` | Everything on Linux, also the page with the real program | 15 minutes |
| `export-check/app/<part>` | Builds the app. The zip is under Artifacts, `Decks-Apple-Silicon` | 6 minutes |
| `export-check/mac/<part>` | Builds it, and starts it on a Mac | 15 minutes |

## Parts

| Part | Files |
|---|---|
| Window, sidebar, places of all pieces | `window.js`, `window.css`, `carry.js` (songs in the hand) |
| Songs | `list.js`, `list.css` |
| Decks | `deck.js`, `deck.css` |
| Waveforms | `wave.js` (how one is drawn), `scroll.js` (the big ones, the whole song), `wave.css` |
| Mixer | `mixer.js`, `mixer.css` |
| Music in | `folders.js`, `folders.css` |
| Music out | `export.js`, `export.css` |
| Shared | `index.html`, `core.js`, `start.js`, `base.css`, `bridge.js` (still the one of the old page) |

A part makes its own elements, in its own place, and never touches those of another part. Its rules in CSS begin with its own classes, such as `.sound .slide`: a rule for `.slide` alone also changes the sliders of the others. [The pieces that all share](drawing/README.md) are in `base.css`.

## What `app` gives to every part

`app.part(name, begin)` registers a part. `begin` runs once, before there are songs.

**What is so now**

- `app.songs`: a Map from id to [track](../BRIDGE.md#ui-contract). `app.playlists`, `app.deleted`, `app.folders`, `app.canUndo`. `app.playlist(key)` finds one, without a key the open one.
- `app.open`: `"all"`, or the key of a playlist. `app.view`: `"one"`, `"two"` or `"music"`. `app.active`: the deck that the keys work on.
- `app.state`: the last `mixState`. `app.decks`: its two decks, or null. `app.stale`: the decks don't answer any more. `app.loading`: the id of the song that is on its way to each deck, or null.
- `app.failed`: why the library couldn't be read, or null. `app.refresh()` tries again.
- `app.place(deck)`: where that deck is heard at this moment, in seconds. `app.moving(deck)`.
- `app.waves.get(id)` is `{data, rate}` or `{error}`, `app.covers.get(id)` is `{data}`, an address for an image. First say what you show with `.want(who, ids)`. It replaces what you wanted before. `app.pictures` is the same as `app.covers` with 400 pixels on a side, for the wall of covers.

**What a hand does**

- `app.load(deck, id)`, `app.press(deck, press, value, event)`, `app.turn(control, deck, value)`.
- `app.change(op, args)` for every correction, playlist and undo. One after the other, and quitting waits for them.
- `app.hear(id, start)` and `app.hush()`: a short listen to a song of the list. `app.hearing` is `{id, time}` or null.
- `app.browse(key)`, `app.show(view)`, `app.refresh()`, `app.say(words)`, `app.call(op, args)`.
- `app.carry(event, {ids, items, from, label})` at a `pointerdown` takes songs into the hand. `app.receive(element, {over, leave, drop})` makes a place for them.
  `ids` are all songs in the hand, and `label` is shown for a single one. `over(load, event)` says whether the place takes them there. A `drop` that returns `false` sends them back. `scroll: load => element` gives what scrolls along while the hand is near its edge, or null. `over` comes again then, because another row lies under the hand. The click at the end of a carry never arrives.
- `app.about(id)` opens what the library knows of one song, with its key to correct, and its file to find when it is missing.
- `app.doubts()` gives the songs that Decks isn't sure about, in the order of the library. `app.doubt(id)` is the question in short words for a `.note`, or null. `app.question(id, element)` opens it at that element, and closes it with a second call. `app.on('doubts')` says that there are others.
- `app.first` is the element that takes the place of the list while there are no songs. It shows and hides itself.
- `app.control(show, send)` for a knob or fader: the hand always wins against an older answer.

**What changed: `app.on(what, fn)`**

`songs`, `song` (id), `playlists`, `open`, `view`, `decks` (another song on a deck), `state` (30 times a second, with the time of the question), `stale`, `frame` (each picture), `wave` (id), `cover` (id), `picture` (id), `hearing`, `progress`, `listening`, `ready` (once, after the first list), `closing`. A part that still has something to save calls `app.change` in `closing`, before it returns.

The core says by itself that the decks don't answer, that a song didn't load and that a change wasn't saved. No other part repeats it.

`loading` (deck): a song was asked for, or it is there, or it didn't come. `app.loading[deck]` is its id meanwhile, and `app.refused[deck]` says why it didn't come.

## Agreed, and not in the program yet

When the program has it, it moves to [BRIDGE.md](../BRIDGE.md).

- `mixHear {id, start}` plays a song of the list in the headphones while a deck plays, and `mixHush` ends it. It refuses with a reason when the headphones have no way of their own, so it can never reach the room. `mixState.hear` is null or `{id, position, speed}`. `app.hear` uses it, so no other part changes.
