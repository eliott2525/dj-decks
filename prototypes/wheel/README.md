# The wheel, from the inside

A wheel that you can order as parts and build: what it turns on, how it feels a hand, and how it comes off. It is drawn for a wheel of 190 mm. The diameter is one number, and everything else follows.

**This is a proposal.** Nobody has built it, and nothing here was measured on a real wheel. The choice belongs to chapter 7. What is settled is in [DECISIONS.md](../../DECISIONS.md).

![The wheel, cut through the middle](out/wheel-190-section.svg)

## Files

| File | What it is |
|---|---|
| [`out/wheel-190.step`](out/wheel-190.step) | The whole wheel in 3D, for any CAD program. Every part has its name and place |
| [`out/wheel-190-section.svg`](out/wheel-190-section.svg) | The drawing above, at real size on A4 |
| [`out/wheel-190-interface.json`](out/wheel-190-interface.json) | What the box must leave free: the hole, the four screws, the room below |
| [`PARTS.md`](PARTS.md) | What to buy and what to have made, with shops and prices |
| `wheel.py` | All sizes in one list at the top, and every part drawn from it |
| `sums.py`, `check.py` | The calculations, and the check that all parts fit |

## Commands

They need [uv](https://docs.astral.sh/uv/), which fetches the CAD library by itself.

| Command | What it does |
|---|---|
| `uv run --with cadquery==2.8.0 build.py --wheel 200 --out my-wheel` | Makes all files for another diameter, also the ones for the laser, the lathe and the printer |
| `uv run --with cadquery==2.8.0 check.py 150 190 238` | Checks these wheels. It stops with an error when parts touch, or when a rule is broken |

## How it turns

The wheel is one unit: an aluminium top (W1) glued on a plastic carrier (W2) that is also the edge you push. One screw (W5) holds it on the axle (A1).

The axle turns in two ball bearings (A2, A3), 14.5 mm apart. A ball bearing always has a little play, and at the edge of the wheel you would feel it. So a wave spring (B2) pushes the lower bearing down all the time. That takes the play out of both.

A magnet (A5) sits in the lower end of the axle. 1.3 mm below it, a chip (S3) reads the direction of its field: 16,384 steps for a turn. It knows the angle itself and doesn't count, so it can't lose steps. Its readings shake by about 3 steps, which is 0.3 ms of music, and over one turn the angle can be wrong by about 1 degree. That error is the same in every turn, so it doesn't add up. Reading eight times per millisecond makes the shaking smaller.

**The brake.** Without a brake, a wheel on ball bearings runs on for a long time. A CDJ has a knob for this, and Pioneer's service manual asks this of a CDJ-2000NXS2 with its knob at maximum: from 3 times normal speed to 1.5 times in [170 ms](https://www.manualslib.com/manual/3353134/Pioneer-Cdj-2000nxs2.html?page=68). A screw with a spring and a plastic nose (B5) rubs on the flange of the axle from below. Turn it in, and the wheel stops sooner: on paper it can be set from 0.35 s to 0.1 s for the same test. A thin nut (B6) holds it where you set it. You reach both from below, when the box is open.

## How a touch reaches the board

1. Your hand touches the aluminium top. Your body can take up a small electric charge, and through your hand the top can now take up more.
2. Under the top lies a copper ring (T2) that stands still. Between them are 3.4 mm of plastic and 1.5 mm of air. The ring feels the change without touching the wheel.
3. A short wire goes from the ring through the base plate to the touch board (T4).
4. Its chip compares what it feels with a moment ago, and says yes or no to the button board, on one wire.

All other metal must be joined to the ground of the touch board with one wire, or the chip has nothing to compare with.

So no wire goes to the wheel, and nothing wears out. The edge is plastic, so a push there turns the wheel and is not a touch.

The button board gets the angle on six wires and the touch on three. Which wire goes where stands in [PARTS.md](PARTS.md#the-two-cables).

Before each measurement, the output of the touch chip lets go for 15 millionths of a second, also while a hand is on the wheel (its datasheet, 3.9.2). The button board must not read that as "no hand". A capacitor of 100 nF from that wire to ground is enough, by calculation. The plan of the button board has it now.

## How to take it off

From above, with the box closed:

1. Lift the cap in the middle (W3) with a fingernail in its notch. It is only pushed in.
2. Undo the screw (W5) with a 3 mm hex key, and hold the edge with your other hand.
3. Lift the wheel off.

The axle, the bearings, the copper ring and the sensor stay in place. No wire has to be unplugged.

To take out the rest, open the box, unplug the two cables, and undo the four screws at the corners (M2) from above. The base plate comes off downwards, with everything on it.

## How to put it together

1. Push the upper bearing (A2) on the axle (A1), then both into the housing (B1) from above.
2. From below: the wave spring (B2), the lower bearing (A3), the circlip (A4). Press the bearing up while you set the circlip.
3. Turn the axle. It must turn without a tight place. If there is one, stop here: the seats don't line up.
4. Glue the magnet (A5) into the axle, level with its end.
5. Label both ends of every wire first, they are all black ([the two cables](PARTS.md#the-two-cables)). Solder the six wires of the angle cable to the sensor board (S2) from below, by the names on the board. Cut what stands out on the side of the chip to less than 0.8 mm.
6. Screw the sensor board to its holder (S1). This comes first, because the axle covers these screws later. The screws fill the holes of the board, so they also put the chip in the middle.
7. Stick the copper on the touch ring (T1). Fold a tab, 5 wide, around the inner edge, and solder the wire to it from below. On top there is no room for solder: the wheel turns 1.5 mm above it.
8. Open the solder bridge "LED EN" on the touch board (T4). Solder its three wires to GND, OUT and VDD.
9. Screw the housing, the touch ring and the touch board to the base plate (B3). Lead the wire of the copper through its hole in the plate, and solder it to PAD.
10. [Measure from the magnet to the chip](PARTS.md#from-the-magnet-to-the-chip). It must be 1.2 to 2.1 mm. Only then screw the holder on.
11. Put a ring terminal under one screw of the housing (B4), and join it to the ground of the touch board. If the metal was coated, scratch it bare there.
12. Hang the base plate under the front sheet with four spacers (M1) and screws (M2).
13. Put the wheel on, tighten its screw, push in the cap.
14. Set the brake, then tighten its nut (B6).

## Build it, or take one from a used player?

Both were looked at. The wheel with the best public facts is the one of the CDJ-1000MK3, because an open player, [TriMixxx](https://github.com/usr-ein/TriMixxx), uses it.

| | Built, as drawn here | From a used CDJ-1000MK3 |
|---|---|---|
| Diameter | your choice, 190 drawn | [210](https://github.com/usr-ein/TriMixxx/blob/main/ref_sizes/jog_front-measured.png), measured on a photo |
| Height it needs, from the top of the wheel down | 39.9 | about [50](https://github.com/usr-ein/TriMixxx/blob/main/ref_sizes/jog_side_2-measured.png), measured on a photo |
| Turns on | an axle with two ball bearings | small plastic rollers under the edge |
| Touch | feels a hand that only lies on it | the top must be pressed down a little |
| Steps in one turn | 16,384 | [12,960](https://github.com/usr-ein/TriMixxx/blob/main/firmwares/trimixxx-midi/lib/JogWheel/JogWheel.hpp) |
| Feel | unknown until one is built | known by every DJ |
| Price for one | about 47 € and 24 $ for the parts with a price. The turned, cut and printed parts have no price yet | TriMixxx paid [50 and 100 €](https://djtechtools.com/2026/10/16/trimixxx-is-a-diy-cdj-built-on-a-raspberry-pi/) for whole players. One in Lille costs [260 €](https://fr.audiofanzine.com/platines-lecteurs-dj-a-plat/pioneer/cdj-1000-mk3/petites-annonces/i.3725682.html) |
| Main risk | nobody has built it | it sets the size of the box, and we need two that feel the same |

**The proposal is to build it.** The box of the [design study](../industrial-design/README.md) has 41.8 in the middle of the wheel. So the drawn wheel fits, and the used one would make the box about 8 mm higher. A first player with a test sound card inside may get a higher box, with about 54. Then the used wheel fits in height too, but the thinner box after it would need another wheel. It also fixes the diameter at 210, and its frame is wider than that.

Newer Pioneer wheels work the same way as this one, but their depth is not public. Buying a CDJ-2000NXS2 wheel as spare parts costs more than 240 € before the wheel itself.

Trying a used player for an evening is still useful: it shows which touch and which weight the owner likes.

## Another diameter

Change one number, and all parts follow: the hole, the screws, the base plate, the copper ring. These three were checked, and they fit in the same depth.

| Wheel | Turning weight | Push of 50 N on the edge | Counts from a hand | Push the brake needs |
|---|---|---|---|---|
| 124 | 208 g | 0.1 mm down | 20, with C2 of 10 nF | 1.2 N. The spring in the list pushes at least 4 N, so this wheel would stop too soon |
| **190** | 418 g | 0.7 mm down | 18, with 10 nF | 8.7 N, and the spring gives 4 to 16 N |
| 238 | 626 g | 1.6 mm down | 17, with 12 nF | 22 N. It needs two brakes, and the place for the second one is there |

The touch chip counts, and says "hand" from 10 counts on. In the table stands the weaker case, a player that is not joined to earth. The chip's sensitivity is set by one small capacitor on its board, called C2. The program picks the smallest one that works, and checks that a larger one still helps if the wires load the chip more than calculated. A hand 10 mm above the top gives less than 9 counts in all three.

## What we know, and how

**Checked on the 3D model, by a program.** Every part was compared with every other part. The drawn shapes don't share space, except where a screw bites. Every screw bites deep enough, and none ends in solid metal. What turns stays at least 0.5 mm away from what stands still, apart from the balls and the nose of the brake. The wheel passes the hole on its way up. Under the lowest point, 1.5 mm stay free.

**Calculated, with guesses in it.** The numbers in the table above. The friction of the plastic nose, the earth of the player and the load of the wires on the touch chip are guesses, and `sums.py` marks each one. If the wires load the chip much more than calculated, it can miss a hand. Then C2 on its board is swapped for a larger one, a part of a few cents.

**From a datasheet.** The 16,384 steps and how much they shake, the load of the bearings, the push of both springs, and that the touch chip doesn't forget a hand that stays. It answers about 10 ms after the hand, worked out from its datasheet.

**Nobody has tried any of this:**

- how it feels: too light, too heavy, too loud
- if the touch works through a turning top, with the real wiring next to it
- if the steel circlip beside the magnet disturbs the angle
- if the brake rubs evenly, and how long its nose lasts
- if a shop turns both bearing seats straight enough
- how much the angle shakes when the wheel stands still

## What the first test should be

Before any metal is made: print the carrier, the touch ring and the holder, and buy the touch board. Any flat aluminium disc can be the top. That tests the largest risk, the touch, with a board of about 6 € and some copper tape. A sheet of metal under the ring stands for the base plate. The owner decides if and when to buy.

## Sources

- How used wheels work: service manuals of the [CDJ-2000NXS2](https://www.manualslib.com/manual/3353134/Pioneer-Cdj-2000nxs2.html?page=78) and the [CDJ-1000MK3](https://github.com/usr-ein/TriMixxx/blob/main/datasheet/pioneer_cdj-1000mk3_sm.pdf). The first says "pressing on the jog dial" where it tests the touch.
- The chips, the bearings and all other parts: [PARTS.md](PARTS.md).
- The box around it: the second round of the [design study](../industrial-design/README.md).
