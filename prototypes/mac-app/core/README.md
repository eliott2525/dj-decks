# What the three designs share

Plain JavaScript modules. No build, no library, no network.

| File | Holds |
|---|---|
| `library.js` | 2,000 invented tracks: `library`, `SAMPLE` (tracks with a known fault), `search(list, text)`, `keyOf(t)`, `keySure(t)`, `keyName('8A')`, `likelyKeys(k)`, `allKeys`, `keysFit(a, b)`, `bpmOf(t)`, `time(seconds)`, `WHY[t.why]` |
| `music.js` | The drawn music: `track.sample(beat, out)`, `track.changes` (where the sound changes), `track.parts`, `places(track)` (three places to check), `clearest(track)`, `votes(track, countAt)` |
| `grid.js` | Beat lines, only calculations: `nearestOne`, `countAt`, `lines`, `shift`, `setOne`, `setOneFrom`, `nudge`, `setTempo` |
| `store.js` | `app`: what the app knows and does. `play`: the place in the track that plays. Read it, it is short |
| `draw.js` | `fit(canvas, w, h)`, `wave(...)` close by, `whole(...)` the whole track, `linesIn(...)`, `pointer(e, el)`, `list({...})` for long lists, `colorsOf` |
| `stage.js` | `stage({...})`: the page around the window. `el(...)`, `keys({...})`, `lights()` |
| `ownfile.js` | Your own track: read in the browser, with a simple beat finder. It is played, never sent |
| `core.test.js` | `bun test prototypes/mac-app/core` |

## A place in a track

A number of beats. 0 is the first kick, 16.5 is halfway between two kicks. The kicks of every track are on whole numbers. `track.grid` says where the app thinks the lines are. `track.truth` is what is right: **a design never reads it.**

## A track

`id title mix name artist genre bpm seconds beats days form folder mb`, `state` (`wait`, `work`, `ready`), `why` (`null`, or why the first beat isn't sure: `one`, `pickup`, `turn`, `lines`, `tempo`), `checked` (you looked at it or repaired it), `grid`, `key`, `mine` (your own file: it sounds).

- `app.needs(t)`: this track waits for you. `app.todo`: all of them. A key that isn't sure never counts.
- Four in ten keys aren't sure. Show it quietly, with a `?`, and repair it with one click.
- About one in 200 tracks is wrong while the app is sure. So every track can be repaired, from every list.

## What a design must do

1. `mount(win)` builds everything inside `win`, 1512 x 860. It gives back `moment(name)`, `frame(now)` and `own(id)`.
2. `moment(name)` shows the right place in the app: `empty adding analysing list doubt key playlist write full pulled back`. The store is already in that state.
3. Listen with `app.on((what, more) => ...)` and draw again. `'theme'` and `'size'` also come through it: draw the canvases again.
4. Use `pointer(e, el)` for places, never `clientX` alone: the window can be scaled.
5. Every button does something. Every repair can be undone (`mod+z`, `app.undo()`), and the design says so on the spot.
6. Text is at least 12 px and easy to read on its ground (4.5 to 1). Things to click are at least 26 px high.
7. Red means one thing: the first beat of a bar.
