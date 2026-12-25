# Parts of one wheel

For a wheel of 190 mm. The numbers in the first column are the same in the 3D file and in the drawing. Prices are from 24 December 2026 (the cables from 25 December), with VAT, without delivery. **Nothing was bought.** "Search" means that I saw the price only in a search result, and not on the page itself.

## To buy

| Part | How many | What exactly | Price | Where |
|---|---|---|---|---|
| A2, A3 | 2 | Ball bearing 61901-ZZ, 12 x 24 x 6, metal shields. Carries 1,460 N at rest ([SKF](https://bepltd.com/cdn/shop/files/SKF-DGBB.pdf)) | 2 x 2.14 € | [123roulement](https://www.123roulement.com/roulement-palier/roulement-bille/simple-rangee/61901-zz) |
| A4 | 1 | Circlip DIN 471, 12 x 1 | 1.00 € | [123roulement](https://www.123roulement.com/accessoire/circlip/exterieur/circlip-ext-12) |
| A5 | 1 | Magnet 6 x 2.5, magnetised across ("diametric"), Radial Magnets 9049 | 0.86 € | [DigiKey](https://www.digikey.fr/en/products/detail/radial-magnets-inc/9049/6030786) |
| B2 | 1 | Wave spring for a bearing of 24 mm, Smalley SSB-0095-S17: 67 N at 1.57 high | not found | [Data](https://www.applied.com/c-smalley-steel-ring-co--ssb-0095-s17/p/102566957), sold in Europe by [AFC](https://www.afceur.com/smalley-products/smalley-wave-springs/) |
| B5 | 1 | Spring plunger M4 x 15 with a plastic nose, Ganter GN 616-M4-KN: 4 to 16 N | not found | [Data](https://www.ganternorm.com/en/products/product-family/Stainless-Steel/GN-616-Spring-Plungers-Housing-Stainless-Steel-Bolt-Stainless-Steel-Plastic), sold in France by [Emile Maurin](https://composants.emile-maurin.fr/) |
| S2, S3 | 1 | Angle sensor AS5048A on the board "Magnetic Encoder", 20 x 15 | 24 $ | [Elecrow](https://www.elecrow.com/magnetic-encoder.html), sent from Japan, delivery and import tax unknown. [Its drawings are public](https://github.com/meerstern/Encoder_TSSOP14) |
| T4 | 1 | Touch chip AT42QT1011 on a board, SparkFun SEN-14520, 25.4 x 33. **Open its solder bridge "LED EN" before the first use**, see [the two cables](#the-two-cables) | 5.57 € | [DigiKey](https://www.digikey.fr/en/products/detail/sparkfun-electronics/14520/8276739) |
| T2 | 1 roll | Copper tape, 50 wide, with glue that conducts | about 26 € | [Conrad](https://www.conrad.fr/fr/p/ruban-adhesif-antistatique-esd-tru-components-cu-f5-0r1000-1569012-cuivre-l-x-l-10-m-x-50-mm-10-m-1569012.html). Any narrow copper tape does it too, in several pieces |
| Glue | 4 sheets | 3M 468MP, 0.13 thick, 10 x 10 cm, between W1 and W2 | 8.16 € for 5 | [Adesivi Sicurezza](https://www.adesivisicurezza.it/en/double-sided-tapes-vhb/915-3m-468mp-double-sided-adhesive-transfer-4-sheets-10x10cm.html) |
| Cable wires | 1 bag of 10 | Wires of 200 mm with a JST **XH** contact on one end, bare on the other, 24 AWG. Nine are needed: six for the angle and three for the touch | 0.90 € | [Audiophonics](https://www.audiophonics.fr/fr/cables-xh-254mm/cable-xh-254mm-femelle-vers-fil-nu-sans-boitier-1-pole-20cm-noir-x10-p-12470.html) |
| Cable plugs | 1 + 1 | Housings JST **XH** for these contacts, with 6 places for the angle and with 4 for the touch | 0.30 € + 0.25 € | Audiophonics, [6](https://www.audiophonics.fr/fr/connecteurs-xh-254mm/boitier-xh-254mm-femelle-6-voies-blanc-unite-p-9508.html) and [4](https://www.audiophonics.fr/fr/connecteurs-xh-254mm/boitier-xh-254mm-femelle-4-voies-blanc-unite-p-9510.html) |
| W5 | 1 | Screw M5 x 12, countersunk, ISO 10642 | not found | hardware shop |
| B4, T6 | 4, 4 | Screws M3 x 8, button head, ISO 7380 | not found | hardware shop |
| T3, S4 | 4, 4 | The same screws, 10 and 16 long | not found | hardware shop |
| S5 | 2 | Screws M3 x 5, countersunk, with thin nuts (1.8 high, DIN 439) | not found | hardware shop |
| B6 | 1 | Thin nut M4 (2.2 high, DIN 439) | not found | hardware shop |
| Wires | 2 short ones | From the copper to the touch board, and from the metal to its ground. The second one with a ring terminal M3 | not found | hardware shop |
| Small glue | a drop | Two-part epoxy for the magnet | not found | hardware shop |
| C2 | a few | Capacitors 0603, X7R, of 12, 15, 18 and 22 nF, in case the touch misses a hand | not found | any electronics shop |
| M1, M2 | 4, 4 | Spacers M4, 5 long, and screws M4 x 14, countersunk | not found | hardware shop. A bag of 100 spacers is 28 € without VAT (search) |

The parts with a price add up to about 47 € and 24 $.

## The two cables

Both end at the button board in a JST XH plug, with 2.5 mm from contact to contact. At the wheel there is no plug: the bare ends are soldered to the two small boards. JST PH looks the same, but has 2.0 mm and doesn't fit.

**P4, the angle: six wires, a plug with six places**

| Place in the plug | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|
| Hole at the sensor board (S2) | 3.3 | GND | CS | CLK | MISO | MOSI |
| Pin of the Pico 2 on the button board | 36, 3.3 V | a ground | 22, GP17 | 24, GP18 | 21, GP16 | 25, GP19 |

**P5, the touch: three wires, a plug with four places**

| Place in the plug | 1 | 2 | 3 | 4 |
|---|---|---|---|---|
| Hole at the touch board (T4) | **leave it empty** | GND | OUT | VDD |
| Pin of the Pico 2 on the button board | 36, 3.3 V, not used | a ground | 26, GP20, through 330 ohm | 27, GP21 |

- **The wires are all black.** Put a label with its name on both ends of each wire before you solder. Write P4 and P5 on the plugs too: the plug of the tempo slider looks the same as P5.
- **Find place 1 before you fill a plug.** Turned round, P4 puts 3.3 V on a data contact, and P5 joins the output of the touch chip to ground. Both can break something. The maker's drawing shows a mark at place 1. Look for it on the real plug and on its other half, and put a dot of paint on both. If you find no mark, stop and ask.
- **Test each finished cable before the first power**, with a multimeter set to beep: each name at the wheel beeps with its pin of the Pico, and with no other name. OUT is the exception: a resistor sits in that line, so the multimeter shows 330 ohm there and may not beep.
- **Go by the names printed on the boards**, never by left and right. On the sensor board they are on the back in the maker's file. The shop's photo shows only the front. If you don't find these six names there, stop and ask. The touch board also has four holes in a row (LED, VDD, OUT, GND), but they are not the four places of the plug. LED stays free. Four wires straight across would give the chip its power the wrong way round, or a short.
- The touch chip gets its power from place 4. So the button board can switch it off and on, and then it learns again what "no hand" is.
- **Cut off the light of the touch board**: open its solder bridge "LED EN". A pin of the Pico feeds this board, and it should not have to feed the light too. The maker's [guide](https://learn.sparkfun.com/tutorials/at42qt101x-capacitive-touch-breakout-hookup-guide/all) says 30 to 40 mA. With the 200 ohm in the maker's board file I get about 6 mA at 3.3 V. The light also takes about 1 mA from the output that the button board reads.
- **Never 5 V on the sensor board.** In the maker's file its 5 V and 3.3 V contacts are joined. The shop's photo shows the same six holes as that file, and fewer small parts. Before the first power, test the bare board with the beep too: the hole 3.3 goes to contacts 11 and 12 of the chip, and not to GND. With the chip up and the six holes towards you, they are the fourth and the third from the left in the far row.

**Cut both to 170 mm, but only for the first box**, the one with the test sound card inside and a front edge of 45 mm. The way to the plug is short there, 17 to 50 mm. The rest lets the front sheet come up 120 mm before you unplug. In the lower box, with a front edge of 34 mm and without that card, the button board stands in another place. The wires of 200 mm are too short for it:

| Box | Angle, P4 | Touch, P5 |
|---|---|---|
| First box, any screen | 170 | 170 |
| Lower box, screen of 7 or 9 inch | 250 | 330 |
| Lower box, screen of 10 inch | 270 | 350 |

These lengths are calculated in the plan of the inside of the box, with 30 mm for the ends. **The board that carries P4 and P5 has not been drawn yet.** The order of the places is agreed between the plans, and no real plug was measured.

## To have made

| Part | What | How | Price |
|---|---|---|---|
| W1 | Top, aluminium, 162 across, 3 thick | laser, from the `.dxf`. Break the upper edge with a file | "from" 33.30 € at [John Steel](https://www.john-steel.com/en/shop/396-custom-cut-3mm-raw-aluminium-sheet.html). That is no quote for this disc |
| W4 | Clamp disc, steel, 26 across, 3 thick, countersunk for M5 | laser, then a countersink | none published |
| B3 | Base plate, aluminium, 172 x 172, 4 thick. Threads: 4 x M4 at the corners (M2), 4 x M3 for the holder (S4), 4 x M3 for the touch board (T6) | laser, then tap | none published |
| A1 | Axle, aluminium 6082 or 7075, flange 60 across, 28 long. One thread M5 in the top, hole 15 deep, thread 10 deep. **Aluminium matters:** steel would bend the field of the magnet | turned, from the `.step` | none published |
| B1 | Housing, aluminium, foot 60 across. Threads in the foot: 4 x M3 for its screws, 2 x M4 for one or two brakes | turned, from the `.step` | none published |
| W2 | Carrier with the edge, 190 across, 12.5 high | 3D print in PETG, from the `.stl`. Needs a printer of at least 200 x 200. Drill the hole in the middle to 12.1 | none published |
| W3, T1, S1, T5 | Cap, touch ring, holder of the sensor, 4 spacers. The screws T3 cut their own thread in the touch ring | 3D print in PETG | none published |

These need offers from shops, by sending them the files. I did not ask for any.

## Fits that matter

| Where | Size | Why |
|---|---|---|
| Axle in the bearings | 12 h6 | The lower bearing must slide on by hand |
| Housing around the bearings | 24 H7 | The lower outer ring must be free to slide, or the spring can't take out the play |
| Both seats of the housing | made without taking it off the lathe | Two seats that don't line up make the wheel stick at one place of its turn |
| Magnet to chip, sideways | at most 0.25 | The angle gets less exact beyond that ([datasheet](https://www.infineon.com/row/public/documents/24/49/infineon-as5048a-as5048b-datasheet-en.pdf)). The drawn gaps add up to 0.18: 0.1 between holder and housing, 0.05 around the magnet, 0.03 at the screws. The rest depends on the printer |
| Magnet to chip, height | 1.3 drawn, **1.2 to 2.1 in the holder** | See below |

## From the magnet to the chip

Three numbers that are easy to mix up. All in mm, and none of them was measured on a real part.

| Where | Distance | Why |
|---|---|---|
| The chip alone | 0.5 to 2.5 | Its datasheet. The holder is not counted in it |
| **Put together, with the holder (S1)** | **1.2 to 2.1**, drawn 1.3 | The floor of the holder stands 0.7 higher than the top of the chip. So at 0.7 the turning axle touches the holder. At 1.2 there is 0.5 of air, and our check wants at least 0.45. 2.1 is our own limit, not the one of the chip: the drawn 1.3 with 0.8 of thin rings. The screws S4 then still bite 2.7 |
| A first test on the table, with the axle in your hand | 1 to 2, by eye | It only shows that the chip answers. It says nothing about the distance in the finished wheel |

Measure before the holder goes on, with the depth rod of a calliper. The magnet must be level with the end of the axle, and the sensor board screwed to the holder.

1. From the underside of the base plate to the end of the magnet: 10.6 in the drawing.
2. In the holder, from its rim down to the top of the chip: 11.9 in the drawing.
3. The second minus the first is the distance.

**Too near:** thin rings around the four screws, between the holder and the base plate. At most 0.8 together in the first box. In the lower box at most 0.5, or the sensor board comes too close to the floor.

**Too far:** rub the rim of the holder on fine sandpaper, at most 0.3. After that the holder rests on the housing (B1), and rubbing changes nothing more. If 0.3 is not enough, a part is not as drawn. Measure the magnet and the holder before you print a new one.

## If something can't be bought

| Instead of | Take | What changes |
|---|---|---|
| Elecrow board | CubeMars board with the same chip, [10.03 €](https://openelab.io/fr/products/cubemars-as5048a-14-bit-encoder) | Its size is not published, and it is marked 5 V. Measure it, then change `sensor` in `wheel.py`. The table of P4 may not fit it |
| AS5048A | MT6835, about 40 times less noise on paper | Wants a larger magnet and up to 28 mA. I found no board with published sizes |
| AT42QT1011 | FDC1004, gives numbers in place of yes or no, and is faster | Four wires, so place 1 of P5 is used too. The button board must change: the parts on its touch line (330 ohm, 4.7 k and 100 nF) are made for yes or no. No finished board was in stock |
| 61901-ZZ | 61901-2RS, rubber seals, 1.74 € | Same size, turns less easily |
| Smalley spring | any wave spring for a 24 mm bearing with 30 to 70 N at 1.5 to 1.7 high | Nothing |

**Don't take the AT42QT1010.** It looks the same, but it forgets a hand that stays on the wheel for about 60 seconds.
