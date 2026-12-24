# The cable from the angle chip to the button board

**Solder six loose wires to the chip's board, and put a JST XH plug with 6 contacts on the other end.** Don't buy the JST PH cable from the parts list of the wheel: its plug doesn't fit, and it is too short.

## Where the plans disagree

| Plan | What it says |
|---|---|
| [Parts of the wheel](../wheel/PARTS.md) | a cable with a JST **PH** plug, 6 contacts, 15 cm, bare wires at the other end |
| [Plan of the inside](../../hardware/inside/PARTS.md), number 23 | loose wires with JST **XH** plugs at the button board |
| Build manual, plug P4 | JST **XH** at the button board, wires cut to 170 |

PH and XH look alike. PH has 2.0 mm from contact to contact, XH has 2.5 ([PH](https://cdn.sparkfun.com/assets/0/e/f/7/2/ePH.pdf), [XH](https://pcb.mit.edu/labs/lab_01_KiCAD/eXH.pdf), copies of the maker's sheets). So six contacts are 10.0 or 12.5 wide, and one never goes into the other.

## Each end alone

| End | What is there | Known from | What it takes |
|---|---|---|---|
| Chip | **No plug.** Six holes in a row, 2.54 apart, 1.0 wide | the [board file of the maker](https://github.com/meerstern/Encoder_TSSOP14), version 1.3 | bare wire, soldered from below. A plug has no room: only 2.2 mm are planned under the board |
| Button board | plug P4, JST XH, 6 contacts | only planned. **That board has not been drawn yet** | housing XHP-6, contacts SXH-001T-P0.6, wire of AWG 28 to 22 |

So the wheel's list and the box only disagree about one end, the one at the button board. There the plan of the box counts, because the other five plugs of that board are XH too.

## The proposed cable

Six wires, 170 long, AWG 26, straight through. Nothing is crossed.

| Wire | Hole at the chip | Contact of P4 | Pin of the Pico 2 |
|---|---|---|---|
| 1 | 3.3 | 1 | 36, 3.3 V |
| 2 | GND | 2 | a ground |
| 3 | CS | 3 | 22, GP17 |
| 4 | CLK | 4 | 24, GP18 |
| 5 | MISO | 5 | 21, GP16 |
| 6 | MOSI | 6 | 25, GP19 |

- The names stand on the **back** of the chip's board. Seen from there the row is mirrored. Go by the names, never by left and right.
- The manual already lists wires with an XH contact on one end, 20 cm long. Cut to 170 they do this job, with one housing of 6 contacts. They may all have one colour, so put a label with its name on each wire, at both ends.
- The housing has a mark at contact 1 in the maker's drawing. Look for it on the real part, and put a dot of paint there on both halves.
- Leave the wires straight for 20 mm behind the holder. They leave away from the DJ.

## Measure before you solder

The board that the shop sells is not quite the one in the maker's file: its photo shows other small parts. So with the real board in your hand, and without power:

1. **From the middle of the first hole to the middle of the sixth.** 12.7 is the 2.54 of the file. If a plug is already on it: 12.5 means XH, 10.0 means PH. Then the cable needs that plug at this end.
2. **Read the six names** on its back, in order.
3. With a multimeter on "beep": the hole 3.3 beeps with contacts 11 **and** 12 of the chip, and not with GND.
4. At the button board, once it exists: from the first to the sixth contact, 12.5.
5. With the finished cable, before the first power: each name at the chip beeps with its pin of the Pico in the table, and with no other one.

Never give this board 5 V: in the maker's file its 5 V and 3.3 V contacts are joined.
