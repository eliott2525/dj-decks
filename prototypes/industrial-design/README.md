# Industrial design study

What could the finished decks look like? Three directions for the whole setup: two players and one mixer, three boxes that belong together. You can turn them, zoom in and touch the controls in a browser.

**The second round** is one design in place of three: the calm grey metal of Plate, built from flat sheets and screws like Kit, with a wheel of 124, 190 or 238 mm. It lives in `src/designs/body.js` and has its own page in `src/body-page/`. The three first designs still work.

**This is an exploration.** Nothing here is decided, and every size is provisional. The real choices belong to chapter 8 (the layout) and chapter 13 (the case). What is settled is in [DECISIONS.md](../../DECISIONS.md).

## Commands

| Command | What it does |
|---|---|
| `bun install` | Once, in this folder |
| `bun scripts/build.js` | Builds the page into `dist/` |
| `bun scripts/build-body.js` | Builds the page of the second round into `dist-body/` |
| `bun scripts/fit.js [design]` | Checks that hands fit and nothing collides, above and under the metal. The second round must also keep the preferred gaps |
| `bun scripts/inside.js [design]` | Checks that the parts inside the boxes of the second round don't touch each other or the metal. `--move <part> x y z` puts a part in a wrong place, to see that the check notices |
| `bun scripts/cost.js` | Measures the metal of the first Plate and the second round, and adds up the rough price: [COST.md](COST.md). `--check` compares the stored numbers |
| `bun test src` | Tests the picture and the keys of the working screen |
| `bun scripts/stats.js [design]` | Counts triangles and looks for broken numbers |
| `bun scripts/shoot.js <folder> plate/setup plate/wheel/graphite/club` | Preview pictures from the real viewer. Needs Chrome |
| `bun scripts/try.js <folder>` | Uses the built page at laptop and phone size, and measures how fast it draws. Needs Chrome |
| `bun scripts/try-body.js <folder>` | The same for the page of the second round. `--only=laptop` or `--only=phone` does one of them |
| `bun scripts/scene.js <design> <finish> <folder> <views>` | Writes a model as plain files for Blender |
| `sh scripts/still.sh <design> <finish> <views>` | One small test still on your own computer. Set `BLENDER` to the program |
| `sh scripts/stills.sh plate/grey/setup/2000x1125/64 ...` | The final stills, on GitHub. It pushes a temporary branch with only this folder, brings the pictures back into `renders/` and deletes the branch. Commit first |
| `bun scripts/glyphs.js` | Makes the letter shapes again after a font changes |

## Where things are

| Path | Holds |
|---|---|
| [SIZES.md](SIZES.md), `src/sizes.js` | Real sizes of hands, parts and existing decks, with sources |
| `src/kit/` | The parts every direction uses: plates, keys, knobs, sliders, sockets, letters, materials |
| `src/designs/` | One file for each direction. All its sizes are in one list at the top |
| `src/viewer/` | Light, materials, camera and touch |
| `src/page/` | The page around the viewer. All its words are in `words.js` |
| `src/body-page/` | The page of the second round, with its own `words.js`. The numbers in it are measured from the models when you build it |
| `src/designs/body.js` | The second round. `P` holds every size, `measure(wheel)` holds the rules that turn a wheel into a box |
| `src/designs/body-parts.js` | What is inside the second round: computer, sound card, power, bearing |
| [COST.md](COST.md) | What the metal could cost, with every source |
| [looks/](looks/README.md) | Look sheets, so the screens can match each direction |

## How a direction is built

A `Face` is a plate with controls in it. It cuts the holes, places the parts, draws the words and remembers every footprint for the fit check. Coordinates are in millimetres: x to the right, z towards you, y up out of the plate, and y = 0 is its surface. Look at `src/designs/plate.js` for a complete example.

A design file exports `{ id, name, number, params, build(), roles, finishes, views, screen }`. `build()` returns:

- `boxes`: `{ id: 'A' | 'M' | 'B', group, x }`. Two identical players: `{ id: 'B', copyOf: 'A', x }`.
- `size`: `{ w, d, h }` of the whole setup.
- `faces`: the faces to check. `room(faceId, x, z)`: free height under the metal at that point. `inside`: big parts in the box, such as the Raspberry Pi.

Materials are names of roles (`body`, `key`, `knob`, `wheelTop`, `mark`, `lampPlay`). `src/kit/finishes.js` gives each role a colour and a surface, a design can change them in `roles`, and a finish can change them again. A new role only needs an entry in `roles`.

Control names the viewer understands: `play`, `cue`, `loop-in`, `loop-out`, `loop-auto`, `loop-size`, `loop-exit`, `jump-back`, `jump-forward`, `tempo`, `wheel`, `screen`. A design with `screen.strip: true` gets a 9 inch screen that works (`src/kit/strip.js`). A design with `strict: true` must keep the preferred gaps of SIZES.md in place of the smallest ones. A wheel made with `motor: true` turns while the track plays.

## Pictures

The stills are not in git: they are big and can always be made again. `scripts/render.py` runs inside [Blender](https://www.blender.org) 5.2.6 and uses the same shapes, colours and cameras as the viewer. Blender follows light the way it really travels, so soft shadows and reflections are right, and one picture takes minutes.

## Tools and licences

No model, texture or picture was downloaded. All shapes and surfaces come from the code in this folder.

| Tool | Licence | Used for |
|---|---|---|
| [three.js](https://threejs.org) | MIT | The 3D in the browser |
| [esbuild](https://esbuild.github.io) | MIT | Puts the page into a few files |
| [opentype.js](https://opentype.js.org) | MIT | Reads letter shapes from the fonts |
| [@napi-rs/canvas](https://github.com/Brooooooklyn/canvas) | MIT | Draws the screens for the stills |
| [Playwright](https://playwright.dev) | Apache 2.0 | The preview pictures and the page test |
| [Blender](https://www.blender.org/about/license/) | GPL | The stills. The licence is about the program, not the pictures |
| [Hanken Grotesk](https://fontsource.org/fonts/hanken-grotesk), [Barlow Semi Condensed](https://fontsource.org/fonts/barlow-semi-condensed), [B612](https://fontsource.org/fonts/b612) | SIL Open Font License | The words on the metal, the screens and the page |
