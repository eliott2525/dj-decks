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
| `out/*.svg` | the exploded pictures: [case](out/case.svg), [base](out/base.svg), [back wall](out/back-wall.svg), [screen sheet](out/screen-sheet.svg), [field sheet](out/field-sheet.svg) |
| [`check.py`](check.py) | looks for collisions, loose parts, short screws, screws out of reach, sheets that do not come off, and fingers that hit something |
| [`check.json`](out/check.json) | what it measured the last time |
| [`draw.py`](draw.py), [`build.py`](build.py) | the pictures, the paper and the command |
| [`place.ts`](place.ts) | hands the numbers of [the plan of the inside](../inside/README.md) to the model, so that none is written down twice |

## Change something

```sh
uv run --with cadquery==2.8.0 --with manifold3d==4.0.0 --with reportlab==5.2.0 --python 3.12 \
  hardware/player/build.py --front 50 --out /some/folder
```

- `--front`, `--screen 7|9|10`, `--wheel`, `--sound "card inside"|"card outside"`: the choices that are still open.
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
