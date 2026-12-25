# The Play and Cue board

**A small board under the two large keys. If a light, a socket or a wire of Play or Cue fails, you open the player, take off two nuts and one plug, and put in another board. A worn switch should come out from above, without opening anything. That is not tried yet.**

This is a proposal, on paper only. Nothing was bought, made or measured, and **no board may be ordered yet**. KiCad's own two checks found nothing wrong in the files. That says nothing about real parts, see [what is still open](#still-open).

![Both sides of the board](out/faces.svg)

## What is on it

| | Part | What it does |
|---|---|---|
| SW1, SW2 | two sockets Kailh PG151101S11, on the lower side | the Cue switch (K1) and the Play switch (K2) plug into them. Nothing is soldered to a switch |
| D1, D2 | two small lights (LEDs), 3.2 x 1.6, on the upper side | they shine up through the foot of the switch |
| J1 | JST XH plug with 5 contacts, S5B-XH-A, lying flat on the lower side | the only cable |
| H1, H2 | two holes of 3.4 | the screws. No copper near them |

There is no chip and no resistor on it. The resistors belong to the board that carries the Pico.

## The five wires

| J1 | Wire | Goes to | Pin of the Pico |
|---|---|---|---|
| 1 | Play key | P1, contact 1 | GP2 |
| 2 | Cue key | P1, contact 2 | GP3 |
| 3 | Play light, plus | P2, contact 1 | GP14 |
| 4 | Cue light, plus | P2, contact 2 | GP15 |
| 5 | Ground | P1, contact 7 | |

P1 and P2 are two of the six plugs of the **carrier**, the board that holds the Pico. **Nobody has drawn the carrier yet.** This board needs it: the carrier must have 4.7 kΩ from each key to 3.3 V, and 330 Ω in each light wire. Without the 330 Ω a light gets too much current, so never connect J1 straight to a Pico.

No other plug of the player has 5 contacts, so J1 fits nowhere else. Its cable splits: three wires go to P1 and two to P2. P1 also takes the four other keys, so all of them share one plug there, and their ground wires meet just before contact 7. The keys work without P2. The lights need both plugs. Contact 3 of P2, the ground for lights, stays empty.

## Where it sits

![The board under the Play key](out/side.svg)

It hangs on two of the eight screws that hold the tray K11 today (F6, left and right between Cue and Play). They become longer:

1. Screw M3 x 20, countersunk, in place of M3 x 10. It still has 6.5 of thread in the tray, so the tray stays fixed when the board comes off.
2. A spacer of 1.5 between the post of the tray and the board. Three washers M3 of 0.5 do it.
3. The board, then a lock nut M3 (DIN 985, 4.0 high). Its plastic ring keeps it from shaking loose. The screw sticks out 2.4 behind it.

The legs of both switches point away from the DJ, and their lights lie on the side of the DJ, as in a keyboard. **Don't turn a switch a quarter.** Its two clips would then meet the holes of the stabilisers K13, with almost nothing to hold on to.

On the left the board passes under K13 by 0.6. In [Cherry's own drawing (page 71, "with frame")](https://github.com/keyboardio/keyswitch_documentation/blob/master/datasheets/Cherry/Keymodule_MX_EN.pdf) the board lies under these parts too, with a small gap of about 0.3. In the 3D model the two touch, because the size of K13 is a guess.

The same board fits the player with the 7, 9 and 10 inch screen.

## How to take it out

1. Shut the computer down, then pull out the power cable. The player has no switch for that yet.
2. Take off the field sheet as in [the player's own steps](../player/README.md#how-it-goes-together), and stand it on its edge, so that you reach both faces.
3. Pull the cable out of J1, in the direction of the Cue key.
4. Undo the two lock nuts (5.5 mm). Hold each screw from the front with the 2 mm hex key, so that it doesn't turn too.
5. Pull the board straight away from the sheet, evenly. The switches stay in the tray. Keep the spacers: they are loose now.

**Putting one in**

1. Look that the legs of both switches are straight.
2. Put the spacers on the two screws. Without them the nuts bend the board, or push the switches out.
3. Press both caps down to their end and keep them there, while you push the board on from behind. A socket may need up to 3 kg, and it is made for 100 times.
4. Turn on the lock nuts until they touch, and a little more. Hold each screw from the front with the 2 mm hex key: the nut would turn it out of the tray.
5. Plug in the cable, then put the field sheet back with its other cables, and the power cable last.

**Changing only a switch.** This is the plan, and nobody has tried it. Shut down and pull out the power cable. Pull off the cap, press the two clips of the switch (on your side and on the far side), and pull it up out of its socket. Look that the legs of the new switch are straight. Hold it with its legs on the far side, press it down until it clicks, and put the cap back. The box stays closed. Press the key: if nothing happens, take the switch out again and look at its legs.

## Files

| File | What it is |
|---|---|
| [`button-board.kicad_pro`](button-board.kicad_pro) | open this one in KiCad 8 or newer. The circuit is in [`.kicad_sch`](button-board.kicad_sch), the board in [`.kicad_pcb`](button-board.kicad_pcb). Change them there |
| [`button-board.kicad_sym`](button-board.kicad_sym), `button-board.pretty/` | our own symbols and pads, drawn from the makers' sizes |
| [`out/print-a4.pdf`](out/print-a4.pdf) | the board at full size: both faces to cut out, and its place in the player with the screws |
| [`check.ts`](check.ts) | checks the KiCad files without KiCad. [`test.ts`](test.ts) puts 21 mistakes in, to see that it finds them |
| [`fit.py`](fit.py) | puts the board into [the 3D model of the player](../player/README.md). [`out/fit.json`](out/fit.json) is what it measured |
| [`wiring.ts`](wiring.ts) | the five wires and the heights, once |
| [`draw.ts`](draw.ts) | makes the page and the two pictures from the KiCad file |

```sh
bun hardware/button-board/check.ts && bun hardware/button-board/test.ts && bun hardware/button-board/draw.ts
uv run --with cadquery==2.8.0 --with manifold3d==4.0.0 --python 3.12 hardware/button-board/fit.py
```

`fit.py --mistakes` puts seven mistakes in.

## What was checked, by calculation

- **Wiring.** The circuit, the board, the list in [`wiring.ts`](wiring.ts) and the pin list of the Pico say the same. The table above was compared by eye. Each wire is one piece of copper.
- **KiCad's own two checks (ERC and DRC).** KiCad 9.0.8 read these files on 25 December 2026, at commit `4966ee61`. No error, no warning, no open connection, and no difference between the circuit and the board. It used the smallest distances from our own project file. A maker of boards can ask for more.
- **J1 against [the drawing of its maker, JST](https://pcb.mit.edu/labs/lab_01_KiCAD/eXH.pdf) (pages 1 to 3).** They agree: contacts 2.5 apart, holes of 0.95 where JST asks for 0.9 to 1.0, 14.9 wide, 11.5 deep, 6.1 high, and the opening 9.2 in front of the contacts. JST shows no mounting hole for this part: its five legs carry it alone. Seen from below, with the opening towards Cue, contact 1 is at the right end, and there it is on our board. That was worked out twice, separately. The cable leaves flat along the board, towards Cue, and no part, hole or bare metal lies in the 14 in front of it.
- **Copper.** At least 0.8 between two wires, 0.54 to the edge, 0.64 to a hole.
- **Room, with the 7, 9 and 10 inch screen.** The board touches the stabilisers K13 on their lower side, without going into them. The sockets stay 1.6 away from them, and the board stays 1.5 from the side plate and from the tray, and 3.3 from the corner block. 1.95 is left above the room for rolled up cable.
- **Out.** The field sheet still comes off with the board on it, the board comes straight out, a key for the nuts reaches them, and there is room to pull out the cable.
- **The clips of the switches.** On both sides there is a full floor of the tray to hold on to. The size of a clip was read from a drawing.
- **Paper.** On the A4 page both lines measure 100.0, and the board 42.0 x 72.0.
- **The files.** Their shape was compared with a real project made by KiCad 8, and a second program, KiCanvas, opens and draws both.

## Still open

**Before anything is ordered**

- [ ] **Run KiCad's two checks again after every change**, also a small one: `kicad-cli sch erc button-board.kicad_sch` and `kicad-cli pcb drc --schematic-parity button-board.kicad_pcb`. The title block of both files and the red line on the A4 page still say that KiCad has not checked them. They were made before the check. Correct them with the next change of the board.
- [ ] **The limits of the maker of the board.** Compare them with ours in `button-board.kicad_pro`. Ask for finished holes of 0.9 to 1.0 at J1: its square legs are 0.91 from corner to corner.
- [ ] **The carrier.** Draw it first, with its plugs P1 and P2, then compare the five wires again.
- [ ] **The paper test.** Print the page and cut the board out of card. The holes can be tried with one real switch, and the place under the tray with the printed corner of the tray K11.
- [ ] **The building manual** still says that plug P2 stays empty. If this board is accepted, contacts 1 and 2 of P2 carry the lights.

**Electrical**

- [ ] **Is the light bright enough?** With 330 Ω and a light of 2 V, 3.9 mA flows. The green Würth 150120VS75000 is made for 20 mA and gives about a fifth of its light at 4 mA, says its data sheet. Try one under a real cap.
- [ ] **Colours.** Only lights of about 2 V work: green (570 nm), yellow, amber, red. Blue and white need about 3 V and would stay almost dark. The colour of Cue is not chosen.
- [ ] **The caps.** They have no place yet where light comes through.
- [ ] **Plus and minus of the lights.** Contact 1 is minus. Compare the mark on the real part with its drawing before you solder.
- [ ] **Contact 1 of J1.** The plug XHP-5 has a notch at its contact 1. The drawing shows no mark on the part that is soldered to the board. Put a real plug in, and look that the notch lies at the small triangle and the number 1, before the first cable is made.
- [ ] **Sockets.** Cherry's [data for this switch](https://cdn.sparkfun.com/assets/a/9/b/6/2/MX2A_RED-Datasheet-EN_US.pdf) says "Hotswap: no", so it isn't made for plug-in sockets. In keyboards it is done all the time. Try one switch.
- [ ] **Sparks from a finger.** The ground of the metal case is still open, and this board has no part against sparks.

**Room**

- [ ] **The stabilisers K13 are a guess**, in size and in the place of their wire. If they reach deeper than 5 below the floor of the switches, the board can't go all the way up. Buy one first.
- [ ] **The window for the light in the foot of the switch.** Cherry says that the clear version has one, not where or how large. It is drawn 5.08 beside the middle, as other keyboard boards do it. Measure it on a real `MX2A-L1NA`.
- [ ] **The two longer screws and the spacers** are not in the player model. The posts of the tray could also become 1.5 longer. Then there are no loose washers.
- [ ] **The cable.** Today's plan has two cables here, for the keys and for the lights (23.59 and 23.60). The one for the keys runs straight through the place of J1. Both must be planned again in `hardware/inside`, as one cable with five wires. To pull out its plug, 13.8 is kept free. The plug alone is 7.75 long, so 6 is left for the wires to bend. Whether that is enough is a guess.
- [ ] **Buy the S5B-XH-A, and not the S5B-XH-A-1.** On the "-1" the opening lies 7.6 in front of the contacts in place of 9.2. JST gives no other size for it alone, so nothing here was checked for it.
- [ ] **The plug slides close over the board.** The drawing gives no number for it. Its other sizes lead to 0 to 0.4. Two covered wires and some printed lines lie under it. Look at it with a real plug.
- [ ] **Changing a switch from above** was not tried, and no tool for it was looked at. When a new switch is pushed in, nothing carries the board below it: the nearest nut is 30 away. A rough calculation gives a bend of 1 mm at 3 kg. Do the first try with the sheet off and a hand behind the board.

## Parts it would need

Nothing was bought, and no price was looked up.

| How many | What |
|---|---|
| 1 | this board, two layers, 1.6 thick |
| 2 | socket Kailh PG151101S11 ([drawing](https://www.kailhswitch.com/Content/upload/pdf/201815927/PG151101S11-MX-Socket.pdf)) |
| 2 | light 1206 of about 2 V, for example green Würth 150120VS75000 ([data](https://www.we-online.com/components/products/datasheet/150120VS75000.pdf)) |
| 1 | JST S5B-XH-A, 6.1 high, without "-1" at the end ([shop](https://www.digikey.com/en/products/detail/jst-sales-america-inc/S5B-XH-A/1651040)) |
| 1 + 5 | plug XHP-5 and contacts SXH-001T-P0.6, for wire of AWG 28 to 22 |
| 2, 2, 6 | screws M3 x 20 countersunk, lock nuts M3 (DIN 985), washers M3 of 0.5 |

The two switches are the ones the player already has.
