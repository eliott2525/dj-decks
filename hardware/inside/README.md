# Inside the first box

Where every part of one player stands, which cables join them, and what stays outside. It is a plan, checked by calculation. **Nothing is bought, and no real part has been measured.** The size of the screen is still open, so the plan exists for 7, 9 and 10 inch.

![The box from above, with both sheets away](out/top-9-inch.svg)

## What came out

- **Everything fits around the wheel, but the box must be higher.** With the test sound card inside, the front edge is 45 mm high. The body study has 33.
- The box is then 324 x 376.9 x 118.4 mm for a 7 or 9 inch screen, and 350 x 401.8 x 128.5 mm for 10 inch. A CDJ-3000 is 118 mm high.
- The test sound card sets this height. It is 47.5 mm high and stands under the back of the screen.
- The glass sits 7.5 mm further right than in the body study, and Browse, Jump back and Jump ahead 3.7 mm (7 and 9 inch). The two music sockets sit 10 mm lower on the slope. The loop knob is gone, two keys for 4 and 8 beats stand in its place.
- Later, with a small sound card on the computer, the front edge can be 34 mm. Two things are not worked out for that version: its sound cables, and the 5 V of the screen.

![A cut through the test sound card](out/cut-right-9-inch.svg)

## The files

| File | What it is for |
|---|---|
| [PARTS.md](PARTS.md) | the numbered parts list: count, source, price, other choices, unknown sizes |
| [out/placement.json](out/placement.json) | every place and size, for programs |
| `out/holes-*.csv` | every hole, for the case. For the keys and knobs only the cap: its middle and size |
| `out/*.svg` | drawings with sizes, for each screen |
| `out/*.step` | the whole box, for a CAD program. Made with `cad.py --step`, not kept in git |
| [model.ts](model.ts) | the source of all of them. Change a number here |

`x` goes to the right, `y` up from the table, `z` towards the DJ. The origin lies on the table in the middle of the box.

## Ports

| Socket of the computer | What goes in |
|---|---|
| USB 2, lower | test sound card |
| USB 2, upper | control board |
| USB 3, lower | small hub with the USB-A and USB-C sockets for music |
| USB 3, upper | free |
| USB-C | power |
| One of the two flat sockets (CAM/DISP) | screen |
| Pins 2 and 6 | 5 V for the screen |
| micro-HDMI, network | free. Used with the box open. Later through the covered hole in the back wall, but first the rolled up cable of the hub must move: it lies behind that hole |

The four USB sockets share 1.6 A with the 27 W supply. The hub gives 0.9 A at most, the sound card takes about 0.5 A and the control board about 0.03 A. That is 1.43 A. The 0.5 A is an estimate: Behringer gives no figure in the guide that comes with the card. Measure it. **Two hungry USB sticks at once may be too much for the hub.** Test it.

## Outside the first box

- the power supply. Only its cable comes in
- the mixer and its cable
- a borrowed screen and keyboard, for setting up
- the second Pico that presses the buttons for the tests, and the measuring cable

## How it opens

1. Take out the screws of the field sheet. Lift it 120 mm straight up, with its cables still on. At the control board, unplug the keys, the lights and the tempo slider, and the two plugs of the wheel.
2. Take out the screws of the screen sheet. Lift it 5 mm square off, over the two music sockets. They stand on a bracket on the back wall and stay in the box. Turn the sheet up a little, no more than 10 degrees, and open the clip that holds the folded flat cable. Then turn the sheet up around its back edge, at least 50 degrees. Unplug the Browse plug, the flat cable and the 5 V.
3. Now every screw on top of the computer is in reach from above. The screws in the floor come from below. The floor stays on.

The cables of the controls and the wheel lie loose on the floor. Never tie them, or the field sheet does not come up far enough to reach the plugs.

The knobs on top of the test sound card can only be reached with the box open. Set its output before you close it.

## The checks

```sh
bun hardware/inside/check.ts          # nine seconds. All six boxes, and 24 mistakes that it must find
bun hardware/inside/check.ts 9        # one screen, with the tightest places and the cables
bun hardware/inside/write.ts          # writes the parts list and everything in out/
bun hardware/inside/write.ts --check  # is out/ still what the model says?
python hardware/inside/cad.py --step  # a second check with real solid shapes, and the CAD files
```

The check asks for 2 mm between parts, 0.5 mm between a cable and a part, room for every plug to come out, a smallest bend for every cable, enough length to open the box, and a free way for both sheets as they come off. Every part must stand on something, every hole must have its part behind it, and spare cable must reach the place where it is rolled up. **The smallest bends are guesses.** The ways leave room for 13 to 18 mm, measured to the middle of the cable. A stiffer cable needs another way, or an angled plug.

What it does not know: how warm the box gets, how strong the clamps are, whether 27 W is enough for the computer, the USB parts and the screen together, and whether the parts have the sizes that the shops and drawings give.

## Measure before the metal is cut

1. The test sound card: height, depth, and the places of its sockets. One mm more in height is one mm more for the front edge.
2. The hub with its loose sockets. No drawing of it exists. Its sizes come from one photo.
3. The screen: how far its four posts stand out, and from which side the flat cable goes in.
4. The thickness of the power cable.
5. How tight the USB 3 cable, the two sound cables and the USB cable of the sound card really bend.
