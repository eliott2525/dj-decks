# The middle of the player, to print and try

**Print five small rings first, then the mount. It shows if a bearing sits well in your printed seats, how much the middle moves, and if the chip gets its distance, before any metal is ordered.**

It copies the middle of [the wheel](../wheel/README.md): two bearing seats, the holder of the angle chip, and arms that reach the four screws of the front sheet. **Nothing was printed, bought or measured.** That the parts fit each other is checked in the computer. That they fit a real bearing is not. The real housing and axle are turned from metal, so their seats must be tried again.

![The mount, cut through the middle](out/section.svg)

| File | What it is |
|---|---|
| [`FILES.md`](FILES.md) | every file for the printer, its size, and the screws |
| [`out/mount.step`](out/mount.step) | all parts in their places, for any CAD program |
| [`mount.py`](mount.py) | the source. `Mount` at the top holds every size that you may change. The rest is read from the wheel |
| [`check.py`](check.py), [`test.py`](test.py) | the check, and the mistakes that it must find |
| [`CABLE.md`](CABLE.md) | the cable from the angle chip to the button board: which plug at which end |

## What you need

- A 3D printer with a bed of 180 x 180 or more, and PETG or PLA. No supports.
- For the samples: **one** bearing 61901-ZZ. The mount takes two.
- For the whole test: the screws in [FILES.md](FILES.md), hex keys of 2 and 2.5, a 5.5 spanner for the small nuts of the board, a caliper, a steel ruler, tape, strips of printer paper, and weights of about 50 g and 100 g.
- Better than paper: a set of feeler gauges, thin steel strips with their thickness written on them. Paper only shows steps of 0.1 mm.
- The wave spring B2 of the wheel, if you have it. Without it you can still do everything, but the axle slides 1.6 mm up and down.

## 1. Find your numbers

A printer makes holes a little too small, and each printer in its own way. Print `1-samples` with the settings that you will use for the mount. One notch is the smallest number.

| Sample | Try it with | Keep the number where | Your number |
|---|---|---|---|
| Q1 rings | the outside of a bearing | **for P2:** you press the bearing in with your thumbs, and it stays when you turn the ring over. **For P1:** it slides in by itself or with a light push, and doesn't rattle. This is often the next number up | P2: ____ P1: ____ |
| Q2 pegs | the hole of a bearing | the bearing slides on with a light push | P7: ____ |
| Q3 collars | the outside of a Q1 ring | it goes over the ring without force and without play. The three widths differ by 0.1 | P3: ____ |
| Q4 tile | an M3 and an M4 nut | the middle pocket is the one in the mount. If a nut only goes into the right one, set `nut_free=0.4` | |

Never hammer a bearing into a sample. If all five are too tight or too loose, measure and make your own numbers: `build.py --set seats=24.5,24.6,24.7`.

The ring Q1 is as thick as the tube of P1. The cup P2 is thicker, so its seat can come out a little different. If the bearing doesn't go into P2 with your thumbs, print P2 with the next number.

Why the lower seat may be looser: the wave spring has to move the lower outer ring, or it can't take out the play.

## 2. Put it together on the table

Print P1, P2, P3 and P7 once, with your numbers. Then the shims P4, four legs P6, and one each of P8 to P11. The arms P5 can wait, unless you want to do the paper test of part 5 first.

**Right way up:**

1. Lay P1 with its flat side up. Drop four M3 nuts into the pockets around the hole. They are for the holder, and the cup will cover them.
2. Put the cup P2 on it, notches above notches. Four M3 x 10 (G1) from below, four nuts from above into the cup. **Turn them only until they touch.** The cup must still move a little.
3. Legs P6 under the corners: slide two nuts into each from the side, then two M3 x 10 from above.
4. Press the first bearing into the cup from above. Push only on its outer ring.
5. Push the test axle P7 through it from above.
6. Lay the bar P9 on the axle. Its two pins go into two of the four holes: take the two that make the bar point at the notches in the rim of the axle. Drop the M4 nut into the bar. Stick the bar to the axle with two strips of tape, and one more over the nut.

**Upside down:**

7. Make two equal piles of books, at least 5 cm high, 3 cm apart. Press the bar against the plate with one hand while you turn everything over, or the axle slides out. The bar hangs in the gap, and the round flange of the axle lies on both piles. Put it near the front edge, so that a finger reaches the nut from below. Now gravity holds every part in its place, and you need only two hands.
8. If you have the wave spring, lay it in the hole. Push the second bearing over the axle and into the hole after it.
9. Cap P8 on the axle, its wide hole up. Then the long M4 x 40 screw. Hold the nut from below with a fingertip until the screw has caught it. **Stop when the cap touches the end of the axle.** You can't see that, but you can measure it: the cap then stands 2.1 mm above the tube of the plate. More only squeezes the plastic.
10. Turn the plate a little by its legs, tighten the four screws of the cup a little, crosswise, and turn again. The books stop the bar, so you don't have to hold it. **The axle itself puts both seats in line.** If it gets harder to turn, loosen them and start again.

Turn it back onto its legs and take the tape off. It is good when the bar goes round without a tight place. A tight place that comes at the same spot in every turn means that the two seats are not in line: step 10 again. Tight everywhere: a seat is too small, or the M4 screw is too tight.

Without the wave spring you can lift the bar by 1.6 mm. That is right: the room of the spring is empty.

**To take it apart:** upside down again, the M4 screw out, the cap off, and lift the plate off the axle. Push a bearing out with something flat and round. If you must push hard on its inner ring, don't use that bearing for the real wheel.

## 3. Measure the wobble

The bar ends where the edge of the wheel will be, 95 mm from the middle. So the movement there is the movement at the edge of the wheel.

![Where the post, the paper and the weight go](out/measure.svg)

Turn the bar so that it lies above two legs: the mount stands best that way. Put the post P11 on the table under one end. Lay a weight of 50 g on that end, and strips of paper under the post, until just one strip still fits between the post and the bar. **If the bar touches the post, the number is worthless.**

*Free space* is always the number of strips that go in between the post and the bar without lifting it. Measure ten strips together with the caliper and divide by ten: that is your paper, about 0.1 mm each.

**Is something loose?** That movement comes when you push.

1. 50 g on the end above the post: free space. The same 50 g on the far end: free space again. The difference is the movement.
2. Do the same with 100 g. Take paper away under the post if the bar touches it.
3. **Loose part = 2 x (movement with 50 g) - (movement with 100 g).** Bending doubles with the weight, and play does not. So this sum leaves only the play.
4. Then press the edge once with a finger, as you would on a wheel, and look. A hand pushes harder than 100 g.

**Is something crooked?** That movement turns with the wheel. Leave 50 g on the far end for all four numbers, so that the loose part always lies on the same side. **After each half turn, move the weight to the end that is now far from the post.**

1. Turn the end above the notches to the post and write down the free space. Half a turn, and write it down again. *First* = end at the notches minus other end. It can be below zero.
2. Turn everything over onto the books and loosen the M4 screw by three turns. Lift the mount off the books, pull the bar a little away from the axle, turn it by half, and let its pins drop into the holes again. Back on the books, tighten. Then measure both ends on the legs again. *Second* = end at the notches minus other end.
3. Half of (*first* + *second*) is the wobble of the axle. The bar's own bend falls out of that sum.
4. With the pins in the other two holes you see the other direction.

| Loose part at the edge | Calculated | Yours |
|---|---|---|
| Bearings alone, no spring, everything else without a gap | 0.04 to 0.24 mm | |
| For each 0.1 mm of gap in one seat | 0.66 mm more | |
| For each 0.1 mm of gap between the axle and one bearing | 0.66 mm more | |
| With the wave spring, and only 50 g | close to 0 | |

**With paper the loose part can be wrong by 0.3 mm**, and the crooked part by 0.1. So paper finds a loose seat. It can't tell the first line of the table from the last one. Feeler gauges can.

The first line comes from the free space inside a normal bearing of this size, 0.003 to 0.018 mm in [SKF's table](https://bepltd.com/cdn/shop/files/SKF-DGBB.pdf). The edge moves 6.6 times as much as a bearing, because it is 95 mm out and the bearings are only 14.5 mm apart. That is also why a seat that is only a little too wide matters so much.

**What is good enough** nobody has decided. The touch ring of the real wheel has 1.5 mm of air above it, so with a movement of 1 mm it still doesn't rub. What your hand accepts is smaller, and only your hand can say it.

## 4. Set the distance to the chip

A magnet in the end of the axle turns above the chip. Drawn is a distance of 1.3 mm. **Keep it between 1.2 and 2.1.** The chip itself allows 0.5 to 2.5 ([parts of the wheel](../wheel/PARTS.md)), but nearer than 1.2 the axle comes too close to the floor of the holder, and at 0.7 it touches.

Try it first with the stand-in P10: it has the size of the real board, and costs almost nothing. Screw it under the holder with the two small screws S5. Their heads go inside the holder.

1. Lay the mount upside down on the books, as in step 7. The cap now points up, between the legs.
2. **A:** lay the steel ruler on the cap, between the legs, and hold it there. With the caliper, measure from the top of the ruler down to the plate. The cap is small and the ruler tilts easily, so measure on both sides and take the middle of the two.
3. **B:** lay the same ruler across the rim of the holder, just beside the chip. Measure from the top of the ruler down to the top of the chip.
4. **Distance = B - A + shims.** The ruler is in both numbers, so its thickness falls out. Drawn, without the ruler: 11.9 - 10.6 = 1.3.
5. Too near: put shims P4 between plate and holder, 0.2 to 0.8. Measure each shim, because a layer this thin rarely comes out right. Too far: rub the rim of the holder on fine sandpaper, a little at a time.
6. Four M3 x 16 (G2) into the nuts from step 1. With all shims they still hold with 1.3 mm of thread. Don't add more.

Turn the axle: it must not touch anything. Do the same again with the real axle, the magnet and the real board. The test axle has a steel screw where the magnet will be, so **the chip can't read an angle on it.**

## 5. In the player

1. **Free test on paper, best before step 1 of part 2:** screw the four arms P5 to the plate P1 alone, screws from the side of the tube, nuts in the arms. Print pages 2 and 3 of the [paper pages](../../hardware/player/out/templates-a4.pdf) of the front sheet at 100 % and tape them together. Lay the plate on them upside down, tube up. Look through the four large holes: each must show a cross in its middle. The screw tips hold the arms 1 mm above the paper, so look straight down.
2. Later, with the real sheet: take the legs off and put the arms on with the same eight screws. Push four M4 nuts into the arms from below, with a strip of tape under each. Then the four screws M4 x 14 of the wheel (M2) from above. The arms are spacer and plate in one, so the spacers M1 are not needed.

**The brake** B5 has its hole on the left. Its M4 nut goes into the foot of the cup from below, so put it in before step 2 if you want to try the brake. **The touch board** T4 has no place on this mount.

The holder P3 is the same part as S1, so it can move into the real wheel. The printed plate and cup are for trying. Strength, heat and years of use were not calculated.

## Change something

```sh
uv run --with cadquery==2.8.0 --python 3.12 build.py                        # all files and all checks
uv run --with cadquery==2.8.0 --python 3.12 build.py --only P1 P2           # only these parts
uv run --with cadquery==2.8.0 --python 3.12 build.py --only player table    # only: does everything fit together?
uv run --with cadquery==2.8.0 --python 3.12 build.py --set seats=24.5,24.6 --out my-mount
```

A change in `../wheel/wheel.py` comes through by itself, but the fit is checked against the finished file `../wheel/out/wheel-190.step`. Make that one again first.

## What is checked

| What | How |
|---|---|
| No two parts share space, on the table and in the player, without shims and with all of them | the solids, against the finished 3D file of the wheel. The touch board T4 to T6 is left out |
| What turns stays at least 0.45 mm away from what stands still | the same |
| Something stops each bearing on its way out, and the long screw holds the cap | each is pushed 0.2 mm the way it could leave |
| The arms reach the four holes of the front sheet | against two files that the mount doesn't take its sizes from: the wheel's `wheel-190-interface.json` and `placement.json` of [the inside](../../hardware/inside/README.md) |
| Each screw has at least 1.2 mm of thread in its nut, and a hex key reaches its head | the solids. Not in it: the long screw G5 and the two small ones S5. You tighten them before the holder goes on, with nothing in front of them |
| Each file is closed, fits the bed and needs no support, and each seat, pin and hole with a fit has its width | read back from the files |
| The check notices mistakes | [`test.py`](test.py) puts some in on purpose |

Calculated and not tried: the wobble. Not looked at: strength, how much the plastic bends, how a printer shrinks a part, whether the arms stay flat, and whether the steps above are easy to do.
