# How a direction is made

A direction is one folder with `index.html`, one script and one style sheet. `strip/` is the example. Everything else is shared, and a direction doesn't change it.

| File | What it gives |
|---|---|
| `../look.css` | Every colour, size of type and gap. A direction uses only these |
| `core/stage.js` | The page around the screen: panel sizes, true size, one or two players, the controls and their keys |
| `core/player.js` | `Player`: the real engine, and everything a screen shows |
| `core/wave.js` | `Tape` (the moving waveform), `Whole` (the whole track), `mini` (one small one in a list). For a direction that draws its own: `Drawing` (a canvas that knows its size), `loopOf`, `waves`, `beatLines` |
| `core/list.js` | `Rows`, a list of thousands that only makes the rows you see, and `put` |
| `core/library.js` | 5,000 invented tracks, `find`, `nextLetters`, `letterOf`, `fitsKey`, `stretchTo` |

The rest makes the sound: `structure.js` and `maker.js` calculate the music, `worklet.js` runs `deck.wasm`, and `engine/` is the source of `deck.wasm`.

## The contract

```js
stage({ name, line, mount, controls, knob, touch, tries, rest, below })
```

`rest` is the list of small buttons under the controls. `[]` hides them, and their keys go on working. `below` is how many pixels stay free under an enlarged screen, so that the controls fit in the window.

`mount(screen, { player, touch })` fills an empty element and gives back:

- `frame(v, t)`: called for each picture. `v` is `player.view(t)`. Write to the page only what changed (`put`).
- `input(e, v)`: what the hands do. Give back `true` when the screen took it. Otherwise the control does its usual job.
- `wantsWheel()`: optional. `true` while the big wheel scrolls something, so that scrolling anywhere on the page turns it.

`e` is `{ id, kind, … }`:

| `id` | `kind` | More |
|---|---|---|
| `knob` | `turn` | `steps` (below 0 is up or left), `rate` (steps a second) |
| `knob` | `down`, `up` | `held` in ms on `up`, `turned` steps while it was pressed. `drag` on `down` when it is the mouse: a turn may still follow |
| `wheel` | `down`, `move`, `up` | `edge` (true) or top (false), `turns` on `move` (1 is once around), `scrolled` when it comes from the mouse wheel, without `down` and `up` |
| any control | `down`, `up` | `held`, `shift` |

Controls that exist: `cue play in out auto halve double back ahead find wave bar knob`. The page adds key lock, quantize, slip, push and tempo itself. Without `input`, `out` leaves a loop that is on, `auto` makes a loop of `player.loopSize` beats or leaves the one that is on, and `halve` and `double` change the loop, or `loopSize` when no loop is on.

With `touch: true`, the mouse is a finger on the screen: a circle of 9 mm shows its size. Use normal pointer events on your elements.

## What `v` holds

`track` (title, full, artist, bpm, key, seconds…), `place`, `cue`, `left` (seconds on the clock), `bpm` (with the tempo), `tempo`, `keyLock`, `bend` (semitones the key moved), `playing`, `state`, `bar`, `beat` (1 to 4), `n` (beats from the start, with a fraction), `phase`, `quantize`, `slip`, `ghost`, `hand`,
`loop` (null, or `start`, `length`, `beats` or null, `lap` in seconds, `done` from 0 to 1), `mark` and `would` (after Loop in: the loop that Loop out would make now),
`with` (what a new track must go with: `track` and `bpm` of the other player when that one plays, otherwise of this one, and then `own` is true),
`grid`: `checking` (the sound isn't all there yet: don't promise anything), `sure`, `unsure` (the analysis says so), `doubtful` (the parts of the track begin on another beat), `set` (by hand).

`player.changesFallOn()` says on which beat of the bar the parts begin, or nothing. `player.moveBars(1)` moves the first beat by one. `player.barHere()` says that the beat you hear now is the first. `player.barShift` and `player.fixed` hold the state, and `player.putBars(shift, fixed)` goes back to one. `player.analysed` is the shift that the analysis gave. `track.off` is the truth that only the makers know: a screen may not read it.

## Rules for each screen

- All sizes are millimetres of the panel: `calc(var(--mm) * n)`. Text is at least `--t-least` (4 mm, which gives capitals of 3 mm). A place to touch is at least 10 mm.
- Red means the first beat of a bar, amber means a loop, green means playing or go. A colour never says something alone: there is always a shape, a word or a number too.
- A loop that is on is visible at all times, also while you search.
- One press goes back to the playing waveform, always the same one.
- A track that plays is never replaced by one short press.
- No hot cues and no sync.
- It works on both panels: `.screen[data-panel="7"]` is the small one.
