# One player as a 3D model

**The body study, the plan of the inside and the wheel are now one model. Change a number and every part, hole and screw follows.**

This is a study. The screen, the height of the front edge and several bought parts are still open. Nothing has been bought, cut or printed.

![One player, taken apart](out/whole.svg)

## What you find here

| File | What it is |
|---|---|
| [`model.py`](model.py) | the source. `Sizes` at the top holds every number that you may change |
| [`PARTS.md`](PARTS.md) | every part number, what holds it, and every placeholder |
| [`out/player.step`](out/player.step) | the whole player for other CAD programs. Every solid has its number as its name |
| [`out/templates-a4.pdf`](out/templates-a4.pdf) | the sheets, walls and floor at full size on A4 |
| `out/*.svg` | the exploded pictures: [closed](out/closed.svg), [case](out/case.svg), [base](out/base.svg), [the base from below](out/from-below.svg), [back wall](out/back-wall.svg), [screen sheet](out/screen-sheet.svg), [field sheet](out/field-sheet.svg) |
| [`check.py`](check.py) | looks for collisions, loose parts, short screws, screws out of reach, sheets that do not come off, and fingers that hit something |
| [`check.json`](out/check.json) | what it measured the last time |
| [`test.py`](test.py) | puts 15 mistakes into the model on purpose and looks if the check finds them |
| [`draw.py`](draw.py), [`build.py`](build.py) | the pictures, the paper and the command |
| [`place.ts`](place.ts) | hands the numbers of [the plan of the inside](../inside/README.md) to the model, so that none is written down twice |

## Change something

```sh
uv run --with cadquery==2.8.0 --with manifold3d==4.0.0 --with reportlab==5.2.0 --python 3.12 \
  hardware/player/build.py --front 50 --out /some/folder
```

- `--front`, `--screen 7|9|10`, `--wheel`: choices that are still open.
- `--sound "card outside" --front 34`: the lower box, with the test sound card beside it on a USB cable. `--sound "small card"` puts the later small sound card on the computer. That one does not fit yet, see below.
- `--set corner=10`: any other number in `Sizes`.
- `--move K1=0,4`: puts Cue 4 mm further away from the DJ. The hole, the tray, its screws and the switch go with it.
- `--only check`: only one thing. `--only exact` compares the true solids, which is slower.

It ends with an error when the check finds a fault. Without `--out` it writes into `out/` and rewrites `PARTS.md`.

## How it goes together

1. **Sides.** Screw the corner blocks (C9, C10, C11) and the bar (C8) between the two sides (C4, C5). Add the front wall (C3).
2. **Back wall.** On the desk: sound sockets (7), bracket (15) with the music sockets (13), cover (C13). Then screw it to the back blocks.
3. **Base.** On the desk: computer (1), button board (16), power clamp (24). Put the floor (C1) under the case. Six screws from below hold it.
4. **From above.** The test sound card (5), its angles and strap, the hub (13b), then the cables.
5. **Screen sheet.** Face down on something soft: screen (9) on its two bars (12), Browse (20), the jump keys. Put it on.
6. **Field sheet.** Face down: the tray with six switches (K11), the slider (21), the wheel. Put it on.

**To open it:** take the screws of the field sheet out and lift it straight off with the wheel. Then lift the screen sheet 5 mm and turn it up. The base also comes off alone, downwards. With the test card inside, first take away its two angles and slide it towards you, because its sockets stand in the back wall.

## What the check looks at

- Every part against every other one. Inside the wheel [its own check](../../prototypes/wheel/README.md) looks, and [the plan of the inside](../inside/README.md) compares its cables with each other.
- Every part lies on the part that holds it, with at least 2 square mm.
- Every screw grips over at least 0.85 of its thickness and does not meet the end of its hole. A straight tool reaches it, either with the box closed or at the step where it goes in.
- The field sheet comes off with the wheel, the screen sheet turns up 50 degrees, and the base comes down. Every cap goes down, and the tempo cap goes from end to end.
- The rooms for plugs, tools and rolled up cable stay empty, and no cable is nearer than 0.5 to a new part.
- The air holes are as large as the plan asks for.
- A large finger with its hand behind it presses Cue and Play from three slopes and three sides.

The two ways to compare parts, by triangles and by true solids, must agree.

## What it does not know

- **It is all calculation.** No part was measured, bought, cut or printed.
- **Strength.** Nobody has calculated how far the sheets bend under a hand. In front of the wheel the field sheet is 16 wide.
- **Wide keys.** Cue, Play, Loop In and Loop Out are wider than one key switch. They stand on a switch and two stabilisers, as in keyboards. That was never tried on a round cap of 40 mm. Try one key first.
- **Cables do not move** in the check. Unplug them before you open the box.
- **Comfort.** The check says that a finger touches nothing else. It does not say that the hand likes the place. Use the A4 pages for that.
- **The later small sound card does not fit yet.** In the box with a front of 34 it stands 16 over the computer. The flat cable of the screen leaves the computer from under it and would run through the card, and the card covers the place where the cooler takes its air. [The plan](../inside/README.md) already leaves its sound cables and the 5 V of the screen open.
- **Open and not drawn:** a power switch, the light in Cue and Play, words on the keys, and the place where the metal is joined to the ground of the electronics.

## Different from the plans it was made from

| What | Plan | Here | Why |
|---|---|---|---|
| Tempo cap, along its way | 15 | 22 | the lever of the slider ends in a T of 18.5 ([maker drawing](https://datasheet.octopart.com/RSA0N1219A03-ALPS-datasheet-182141653.pdf)) |
| Screws of the two sheets | on the seam between side and corner block | in the middle of the block | on the seam half of the thread is missing |
| Sides | end at the inner face of the walls | end at the outer face | a slot of 4 x 3 stayed open at each corner |
| Corners of the window for the test sound card | radius 3 | radius 2 | a card with square corners touches |
| Music sockets | blocks wider than their holes | with a narrower nose, a guess | they would not go through the sheet |
