# The new window

Two decks on top, the music below, and the sidebar over the full height. The app still opens [the old page](../ui/index.html). This one takes its place when it can do the same.

Plain JavaScript and CSS, without a build step. [The messages](../BRIDGE.md) to the program are the same for both pages.

## Try it in a browser

From the folder `mac`:

```bash
bash tests/try.sh /tmp/decks-window
```

Then open `/tmp/decks-window/index.html`. [A pretend program](../tests/pretend.js) answers, with 5,000 invented songs and no sound. Songs 4 to 9 are the awkward ones: no beats, no key, a very long title, a missing file, and two that aren't prepared yet. `?songs=0` starts empty. In a test, `pretend.asks` has every message that the window sent, `pretend.slow` makes the answers late, and `pretend.desk` is the state of the decks.

The tests of each part are one file in [tests/page](../tests/page/hand.py), which belongs to the same owner as the part: `songs.py`, `decks.py` and so on. Push a commit to `export-check/page/<part>`, and GitHub runs all of them in Chromium and WebKit, without Rust.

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

A part makes its own elements, in its own place, and never touches those of another part. Its rules in CSS begin with its own classes.

## What `app` gives to every part

`app.part(name, begin)` registers a part. `begin` runs once, before there are songs.

**What is so now**

- `app.songs`: a Map from id to [track](../BRIDGE.md#ui-contract). `app.playlists`, `app.deleted`, `app.folders`, `app.canUndo`. `app.playlist(key)` finds one, without a key the open one.
- `app.open`: `"all"`, or the key of a playlist. `app.view`: `"one"`, `"two"` or `"music"`. `app.active`: the deck that the keys work on.
- `app.state`: the last `mixState`. `app.decks`: its two decks, or null. `app.stale`: the decks don't answer any more.
- `app.place(deck)`: where that deck is heard at this moment, in seconds. `app.moving(deck)`.
- `app.waves.get(id)` is `{data, rate}` or `{error}`, `app.covers.get(id)` is `{data}`, an address for an image. First say what you show with `.want(who, ids)`. It replaces what you wanted before.

**What a hand does**

- `app.load(deck, id)`, `app.press(deck, press, value, event)`, `app.turn(control, deck, value)`.
- `app.change(op, args)` for every correction, playlist and undo. One after the other, and quitting waits for them.
- `app.hear(id, start)` and `app.hush()`: a short listen to a song of the list. `app.hearing` is `{id, time}` or null. While a deck plays, it is in the headphones, or refused when they have no outputs of their own.
- `app.browse(key)`, `app.show(view)`, `app.refresh()`, `app.say(words)`, `app.call(op, args)`.
- `app.carry(event, {ids, items, from, label})` at a `pointerdown` takes songs into the hand. `app.receive(element, {over, leave, drop})` makes a place for them.
- `app.control(show, send)` for a knob or fader: the hand always wins against an older answer.

**What changed: `app.on(what, fn)`**

`songs`, `song` (id), `playlists`, `open`, `view`, `decks` (another song on a deck), `state` (30 times a second, with the time of the question), `frame` (each picture), `wave` (id), `cover` (id), `hearing`, `progress`, `listening`, `ready`, `closing`.
