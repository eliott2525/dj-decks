# Industrial design study

What could the finished decks look like? Three directions for the whole setup: two players and one mixer, three boxes that belong together. You can turn them, zoom in and touch the controls in a browser.

**This is an exploration.** Nothing here is decided, and every size is provisional. The real choices belong to chapter 8 (the first wheel) and chapter 13 (cases). What is settled is in [DECISIONS.md](../../DECISIONS.md).

## Commands

| Command | What it does |
|---|---|
| `bun install` | Once, in this folder |
| `bun scripts/build.js` | Builds the page into `dist/` |
| `bun scripts/fit.js [design]` | Checks that hands fit and nothing collides, above and under the metal |
| `bun scripts/stats.js [design]` | Counts triangles and looks for broken numbers |
| `bun scripts/shoot.js <folder> plate/setup plate/wheel/graphite/club` | Preview pictures from the real viewer. Needs Chrome |
| `bun scripts/glyphs.js` | Makes the letter shapes again after a font changes |

## Where things are

| Path | Holds |
|---|---|
| [SIZES.md](SIZES.md), `src/sizes.js` | Real sizes of hands, parts and existing decks, with sources |
| `src/kit/` | The parts every direction uses: plates, keys, knobs, sliders, sockets, letters, materials |
| `src/designs/` | One file for each direction. All its sizes are in one list at the top |
| `src/viewer/` | Light, materials, camera and touch |
| [looks/](looks/README.md) | Look sheets, so the screens can match each direction |

## How a direction is built

A `Face` is a plate with controls in it. It cuts the holes, places the parts, draws the words and remembers every footprint for the fit check. Coordinates are in millimetres: x to the right, z towards you, y up out of the plate, and y = 0 is its surface. Look at `src/designs/plate.js` for a complete example.

A design file exports `{ id, name, number, params, build(), roles, finishes, views, screen }`. `build()` returns:

- `boxes`: `{ id: 'A' | 'M' | 'B', group, x }`. Two identical players: `{ id: 'B', copyOf: 'A', x }`.
- `size`: `{ w, d, h }` of the whole setup.
- `faces`: the faces to check. `room(faceId, x, z)`: free height under the metal at that point. `inside`: big parts in the box, such as the Raspberry Pi.

Materials are names of roles (`body`, `key`, `knob`, `wheelTop`, `mark`, `lampPlay`). `src/kit/finishes.js` gives each role a colour and a surface, a design can change them in `roles`, and a finish can change them again. A new role only needs an entry in `roles`.

Control names the viewer understands: `play`, `cue`, `loop-in`, `loop-out`, `loop-auto`, `loop-size`, `loop-exit`, `jump-back`, `jump-forward`, `tempo`, `wheel`, `screen`. A wheel made with `motor: true` turns while the track plays.
