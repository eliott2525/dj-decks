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
| [`test.py`](test.py) | puts 22 mistakes into the model on purpose and looks if the check finds them |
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

1. **Sides.** Screw the corner blocks (C9, C10, C11) and the bar (C8) between the two sides (C4, C5). Add the front wall (C3). Glue the four spacers F4 on the sloping tops of the front and back blocks, over the holes. Otherwise they slide off.
2. **Back wall.** On the desk: sound sockets (7), bracket (15) with F16 and only then the music sockets (13), cover (C13). Then screw it to the back blocks.
3. **Base.** On the desk: spacers (22), computer (1) with its cooler (2), button board (16), power clamp (24). Put the floor (C1) under the case. Six screws F2 from below hold it.
4. **From above.** The test sound card (5): put it down 6.5 in front of its place, then slide it back into its window. Its two angles, with a flat spanner on the nuts. Then the strap, the hub (13b) and the cables.
5. **Screen sheet.** Stand it on its edge, so that you reach both faces. Screw the four spacers F9 on with F8. Click the two switches into K12 and screw it on. Solder Browse (20) to its board (20b), and screw the board on with F19. Hang the screen (9) with its two bars (12) on the spacers. Press on the two jump caps and the Browse knob: it hides the screws F19. Put the sheet on: two screws at the back, two at the joint.
6. **Field sheet.** Also on its edge: the tray K11 with six switches and four stabilisers, the slider (21), and the wheel with its four screws M2. Press on the six caps and the tempo cap. Plug in the cables, then put the sheet on.

**To open it:** take the four screws of the field sheet out, lift it a little, unplug its cables, and lift it off with the wheel. Then the screen sheet: four screws, 5 mm up, then turn it up. Unplug its cables too.

**To take the base off:** with the test sound card inside, first open both sheets. Take away the hub, the strap and the two angles (their nuts are inside), and slide the card 6.5 towards you, because its sockets stand in the back wall. Then the six screws F2. Without the card, the sheets can stay on, but the cables must be unplugged.

**Tools:** hex keys of 1.5, 2 and 2.5, flat spanners of 5.5 and 7, a drill of 2.5 and a tap M3 for the blocks and the bar, a soldering iron.

## What the check looks at

- Every part against every other one. Inside the wheel [its own check](../../prototypes/wheel/README.md) looks, and [the plan of the inside](../inside/README.md) compares its cables with each other.
- Every part lies on the part that holds it, with at least 2 square mm, and has all its screws and nuts.
- Every screw grips over at least 0.85 of its thickness (the thin frame of the slider and the short screws F13 less), and does not meet the end of its hole. Behind a screw in the case 1.5 stays free for the tap, and between two threads 0.9 of metal. A tool reaches it from outside, or at the step where it goes in.
- The field sheet comes off with the wheel, the screen sheet turns up 50 degrees, and the base comes down. Every cap goes down without rubbing on its switch, and the tempo cap goes from end to end.
- The rooms for plugs, tools and rolled up cable stay empty, and no cable is nearer than 0.5 to a new part.
- The air holes are as large as the plan asks for.
- Everything that the check of the plan itself says about the same choice.
- A large finger with its hand behind it presses Cue and Play from three slopes and three sides.

The two ways to compare parts, by triangles and by true solids, must agree.

## What it does not know

- **It is all calculation.** No part was measured, bought, cut or printed.
- **Strength.** Nobody has calculated how far the sheets bend under a hand. In front of the wheel the field sheet is 16 wide. The heads of the four screws F8 leave 1.05 of metal to the window of the screen.
- **Wide keys.** Cue, Play, Loop In and Loop Out are wider than one key switch. They stand on a switch and two stabilisers, as in keyboards. That was never tried on a round cap of 40 mm. Try one key first.
- **Cables do not move** in the check. Unplug them before you open the box.
- **Comfort.** The check says that a finger touches nothing else. It does not say that the hand likes the place. Use the A4 pages for that.
- **The later small sound card does not fit yet.** In the box with a front of 34 it stands 16 over the computer. The flat cable of the screen leaves the computer from under it and would run through the card, and the card covers the place where the cooler takes its air. [The plan](../inside/README.md) already leaves its sound cables and the 5 V of the screen open.
- **Open and not drawn:** a power switch, the light in Cue and Play, words on the keys, and the place where the metal is joined to the ground of the electronics.

## Different from the plans it was made from

| What | Plan | Here | Why |
|---|---|---|---|
| Tempo cap, along its way | 15 | 22 | the lever of the slider ends in a T of 18.5 ([maker drawing](https://datasheet.octopart.com/RSA0N1219A03-ALPS-datasheet-182141653.pdf)) |
| Browse | a thread of its own | soldered to a small board, on two screws under the knob | the [maker drawing](https://cdn-reichelt.de/documents/datenblatt/F100/402097STEC12E08.PDF) shows no thread and no nut |
| Flat cable at the computer | socket CAM/DISP 0 | socket CAM/DISP 1, 6.3 further to the right | the maker of the screen uses that one |
| Screws of the sound sockets | button heads | countersunk heads | the holes of the sockets are countersunk |
| Screws of the two sheets | on the seam between side and corner block | in the middle of the block | on the seam half of the thread is missing |
| Sides | end at the inner face of the walls | end at the outer face | a slot of 4 x 3 stayed open at each corner |
| Corners of the window for the test sound card | radius 3 | radius 2 | a card with square corners touches |
| Music sockets | blocks wider than their holes | with a narrower nose, a guess | they would not go through the sheet |
