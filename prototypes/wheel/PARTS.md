# Parts of one wheel

For a wheel of 190 mm. The numbers in the first column are the same in the 3D file and in the drawing. Prices are from 24 December 2026, with VAT, without delivery. **Nothing was bought.** "Search" means that I saw the price only in a search result, and not on the page itself.

## To buy

| Part | How many | What exactly | Price | Where |
|---|---|---|---|---|
| A2, A3 | 2 | Ball bearing 61901-ZZ, 12 x 24 x 6, metal shields. Carries 1,460 N at rest ([SKF](https://bepltd.com/cdn/shop/files/SKF-DGBB.pdf)) | 2 x 2.14 € | [123roulement](https://www.123roulement.com/roulement-palier/roulement-bille/simple-rangee/61901-zz) |
| A4 | 1 | Circlip DIN 471, 12 x 1 | 1.00 € | [123roulement](https://www.123roulement.com/accessoire/circlip/exterieur/circlip-ext-12) |
| A5 | 1 | Magnet 6 x 2.5, magnetised across ("diametric"), Radial Magnets 9049 | 0.86 € | [DigiKey](https://www.digikey.fr/en/products/detail/radial-magnets-inc/9049/6030786) |
| B2 | 1 | Wave spring for a bearing of 24 mm, Smalley SSB-0095-S17: 67 N at 1.57 high | not found | [Data](https://www.applied.com/c-smalley-steel-ring-co--ssb-0095-s17/p/102566957), sold in Europe by [AFC](https://www.afceur.com/smalley-products/smalley-wave-springs/) |
| B5 | 1 | Spring plunger M4 x 15 with a plastic nose, Ganter GN 616-M4-KN: 4 to 16 N | not found | [Data](https://www.ganternorm.com/en/products/product-family/Stainless-Steel/GN-616-Spring-Plungers-Housing-Stainless-Steel-Bolt-Stainless-Steel-Plastic), sold in France by [Emile Maurin](https://composants.emile-maurin.fr/) |
| S2, S3 | 1 | Angle sensor AS5048A on the board "Magnetic Encoder", 20 x 15 | 24 $ | [Elecrow](https://www.elecrow.com/magnetic-encoder.html), sent from Japan, delivery and import tax unknown. [Its drawings are public](https://github.com/meerstern/Encoder_TSSOP14) |
| T4 | 1 | Touch chip AT42QT1011 on a board, SparkFun SEN-14520, 25.4 x 33 | 5.57 € | [DigiKey](https://www.digikey.fr/en/products/detail/sparkfun-electronics/14520/8276739) |
| T2 | 1 roll | Copper tape, 50 wide, with glue that conducts | about 26 € | [Conrad](https://www.conrad.fr/fr/p/ruban-adhesif-antistatique-esd-tru-components-cu-f5-0r1000-1569012-cuivre-l-x-l-10-m-x-50-mm-10-m-1569012.html). Any narrow copper tape does it too, in several pieces |
| Glue | 4 sheets | 3M 468MP, 0.13 thick, 10 x 10 cm, between W1 and W2 | 8.16 € for 5 | [Adesivi Sicurezza](https://www.adesivisicurezza.it/en/double-sided-tapes-vhb/915-3m-468mp-double-sided-adhesive-transfer-4-sheets-10x10cm.html) |
| Cables | 1 + 1 | JST-PH, 6 contacts for the angle and 4 for touch, 15 cm | 1.20 € for the one with 6 | [Audiophonics](https://www.audiophonics.fr/fr/cables-ph-20mm/nappe-ph-20mm-connecteur-femelle-6-pins-vers-fils-nus-15cm-unite-p-12883.html) |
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
| Magnet to chip, height | 1.3 drawn, 0.5 to 2.5 allowed | Paper under the holder can correct it |

## If something can't be bought

| Instead of | Take | What changes |
|---|---|---|
| Elecrow board | CubeMars board with the same chip, [10.03 €](https://openelab.io/fr/products/cubemars-as5048a-14-bit-encoder) | Its size is not published, and it is marked 5 V. Measure it, then change `sensor` in `wheel.py` |
| AS5048A | MT6835, about 40 times less noise on paper | Wants a larger magnet and up to 28 mA. I found no board with published sizes |
| AT42QT1011 | FDC1004, gives numbers in place of yes or no, and is faster | Same four wires. No finished board was in stock |
| 61901-ZZ | 61901-2RS, rubber seals, 1.74 € | Same size, turns less easily |
| Smalley spring | any wave spring for a 24 mm bearing with 30 to 70 N at 1.5 to 1.7 high | Nothing |

**Don't take the AT42QT1010.** It looks the same, but it forgets a hand that stays on the wheel for about 60 seconds.
