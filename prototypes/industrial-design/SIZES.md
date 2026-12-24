# Sizes for the 3D models

All sizes are in millimetres. The same numbers are in [src/sizes.js](src/sizes.js). The code in the first column links the two files.

What the last column means:

- **read**: read from the source in the link.
- **measured**: I measured it on the maker's drawing. It can be wrong by about 1 mm.
- **shop page**: only a shop gives this number.
- **estimate**: my estimate, with the reason. Check it before you cut or buy a part.

## Hands

Small = 5th percentile woman. Large = 95th percentile man. Only 5 in 100 women are smaller, and 5 in 100 men are larger.

| What | Size in mm | Source | Status |
|---|---|---|---|
| H1 Index finger width, at the middle joint | 16 to 23 | [Bodyspace, table 5.1](https://eprints.ulbi.ac.id/1693/1/Bodyspace%20Ebook%20Ergonomic.pdf) | read. I found no width for the tip. The tip is a little narrower, so this is safe |
| H2 Thumb width, at the joint | 17 to 26 | [Bodyspace, table 5.1](https://eprints.ulbi.ac.id/1693/1/Bodyspace%20Ebook%20Ergonomic.pdf) | read |
| H3 Hand width without the thumb | 69 to 96 | [Bodyspace](https://eprints.ulbi.ac.id/1693/1/Bodyspace%20Ebook%20Ergonomic.pdf) (69), [ANSUR II](https://www.openlab.psu.edu/ansur2/) (96) | read. 96 is my calculation from the 4,082 men in the data. ANSUR II gives 72 for a small woman |
| H3 Hand width with the thumb, large man | 114 | [Bodyspace, table 5.1](https://eprints.ulbi.ac.id/1693/1/Bodyspace%20Ebook%20Ergonomic.pdf) | read |
| H4 Hand length | 159 to 210 | [Bodyspace](https://eprints.ulbi.ac.id/1693/1/Bodyspace%20Ebook%20Ergonomic.pdf) (159), [ANSUR II](https://www.openlab.psu.edu/ansur2/) (210) | read. 210 is my calculation from the data. ANSUR II gives 165 for a small woman |
| H5 Useful span, thumb to ring finger | 109 to 162 | [Bodyspace, table 5.1](https://eprints.ulbi.ac.id/1693/1/Bodyspace%20Ebook%20Ergonomic.pdf) | read |
| H5 Useful span, thumb to index finger | 100 to 145 | none | my estimate, because the book only gives thumb to ring finger. I took about 10% less |

## Space between controls

"Gap" is from edge to edge. The standard is [MIL-STD-1472H](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf), a US military design standard. Real DJ mixers put controls closer than it asks.

| What | Size in mm | Source | Status |
|---|---|---|---|
| S1 Button for a finger, diameter | at least 10 | [MIL-STD-1472H, figure 14](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) | read. The maximum is 25 |
| S1 Button for a finger, preferred | 15 | none | my estimate, because it is between the minimum (10) and the maximum (25) |
| S1 Button for the thumb, diameter | at least 19 | [MIL-STD-1472H, figure 14](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) | read |
| S2 Gap between buttons | 6 minimum, 13 preferred | [MIL-STD-1472H, figure 14](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) | read. This is for buttons pressed one after the other. For one finger at random: 13 and 50 |
| S3 Knob diameter | 10 minimum, 17 preferred | [MIL-STD-1472H, figure 10](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) (10), mixers in P5 (17) | read (10), measured (17) |
| S4 Gap between knobs | 16 minimum, 25 preferred | [DJM-A9 manual](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf) (16), [MIL-STD-1472H, figure 10](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) (25) | measured (16), read (25). The standard calls 25 the minimum and 50 the best. The Xone:96 goes down to 8 |
| S5 Sliders side by side, centre to centre | 35 minimum, 43 preferred | [Xone:96 manual](https://www.jpleisure.co.uk/Data/allenandheath_xone96_manual.pdf), [DJM-A9 manual](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf) | measured |
| S5 Gap between slider caps | at least 13 | [MIL-STD-1472H, figure 19](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) | read. This is the rule for slide switches. I found no rule for sliders |
| S6 Gap between a button and a knob | 13 | [MIL-STD-1472H, table III](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) | read |

## Wheels and whole devices

Box sizes are width x depth x height.

| What | Size in mm | Source | Status |
|---|---|---|---|
| W1 CDJ-3000 wheel | 206 | [Maker, spec sheet](https://brandbox.tools.pioneerdj.com/components/render/cdj-3000-specs.html) | read |
| W2 CDJ-2000NXS2 wheel | 206 | [DJ Resource](https://www.djresource.eu/Gearbase/gear/3524/Pioneer-DJ-CDJ-2000NXS2/) | read, but it is not the maker's page |
| W3 Denon SC6000 wheel | 216 | [Maker's summary PDF](https://im.static-thomann.de/pics/atg/atgdata/document/misc/482556_dj_sc6000_summary_en.pdf) | read, but the PDF disagrees with itself: 8.5 inch (216) in the text, 204 in the table |
| W4 Small player, XDJ-700 wheel | 138.2 | [Maker's page](https://www.pioneerdj.com/en/product/player/xdj-700/black/specifications/) | a search tool gave me this number from the page. I could not see it on the page myself |
| W5 Small controller, DDJ-FLX4 wheel | 111.6 | [Maker's page](https://www.pioneerdj.com/en-us/product/controller/ddj-flx4/black/specifications/) | same as W4 |
| W6 7 inch record | 174.6 | [RIAA bulletin E4](https://www.bostonaudiosociety.org/pdf/RIAA%20Bulletins%20E1%20&%20E4_1978%20LP%20dimensional%20standards.pdf) | read, plus or minus 0.8 |
| W7 12 inch record | 301.6 | [RIAA bulletin E4](https://www.bostonaudiosociety.org/pdf/RIAA%20Bulletins%20E1%20&%20E4_1978%20LP%20dimensional%20standards.pdf) | read, plus or minus 0.8 |
| W8 CDJ-3000 box | 329 x 453 x 118, 5.5 kg | [Maker's page](https://www.pioneerdj.com/en/product/player/cdj-3000/black/specifications/) | read |
| W9 CDJ-2000NXS2 box | 320 x 414.4 x 113.2, 5.7 kg | [Manual](https://manualslib.com/manual/1188829/Pioneer-Cdj-2000nxs2.html?page=13) | read |
| W10 Denon SC6000 box | 320 x 419 x 135, 3.99 kg | [Maker's summary PDF](https://im.static-thomann.de/pics/atg/atgdata/document/misc/482556_dj_sc6000_summary_en.pdf) | read. Do not trust the weight: one shop says 5.75 kg |
| W11 DJM-A9 mixer box | 407.4 x 458.3 x 107.9, 10.2 kg | [Maker's page](https://www.pioneerdj.com/en/product/mixer/djm-a9/black/specifications/) | read |
| W12 PLAYdifferently Model 1 mixer box | 320 x 370 x 115, 5.4 kg | [Shop page](https://www.juno.co.uk/products/playdifferently-model-1-6-channel-analogue-dj-mixer/1071370-01/) | shop page. Another shop says 368 deep and 104 high |
| W13 Xone:96 mixer box | 336 x 410 x 109, 7 kg | [Maker's drawing](https://www.jpleisure.co.uk/Data/allenandheath_xone96_techdrawing.pdf) | read. The manual says 339 wide |
| W14 CDJ-3000X box (newer player) | 344.6 x 490.4 x 130.1, 6.0 kg | [Maker's page](https://alphatheta.com/en/product/player/cdj-3000x/black/) | read |

## Sliders

| What | Size in mm | Source | Status |
|---|---|---|---|
| L1 45 mm slider body | 60 long, 9.3 wide, 7 deep, 10.5 with pins | [Bourns PTL](https://www.bourns.com/docs/Product-Datasheets/PTL.pdf) | read |
| L2 60 mm slider body | 75 long, 9.3 wide, 7 deep, 10.5 with pins | [Bourns PTL](https://www.bourns.com/docs/Product-Datasheets/PTL.pdf) | read |
| L3 100 mm slider body | 128 long, 9.3 wide, 7 deep, 10.5 with pins | [Bourns PTL](https://www.bourns.com/docs/Product-Datasheets/PTL.pdf) | read |
| L4 Slot in the panel | 3 wide, travel + 7 long | [DJM-A9 manual](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf), [Bourns PTL](https://www.bourns.com/docs/Product-Datasheets/PTL.pdf) | measured (3 wide). The length is from Bourns: 67 for 60 mm, 107.6 for 100 mm |
| L5 Slider cap, seen from above | 21 across the travel, 10 along it | [DJM-A9](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf), [Xone:96](https://www.jpleisure.co.uk/Data/allenandheath_xone96_manual.pdf) | measured. The two mixers are almost the same |
| L5 Slider cap height | 11 | none | my estimate, because the drawings only show the top |
| L6 Stronger sliders, 60 and 100 mm | 88 and 128 long, 16 wide, 8 deep, 18.5 with pins | [ALPS RS60N, RSA0N](https://static.chipdip.ru/lib/296/DOC043296019.pdf) | read |

## Low profile keys

The key is the Kailh Choc V1 (PG1350).

| What | Size in mm | Source | Status |
|---|---|---|---|
| K1 Hole in the plate | 13.8 x 13.8, and the edge above is 15 x 15 | [Kailh drawing](https://p.globalsources.com/IMAGES/PDT/SPEC/629/K1236190629.pdf) | read from the body size. Cut one test hole first |
| K2 Centre to centre | 18 x 17, with caps of 17.5 x 16.5 | [Keyboard shop article](https://showcase.beekeeb.com/choc-spaced-chocv2-keycaps/) | shop page |
| K3 Travel | 3.0, and it switches at 1.5 | [Kailh drawing](https://p.globalsources.com/IMAGES/PDT/SPEC/629/K1236190629.pdf) | read |
| K4 Height above the plate | 5.8 without a cap | [Kailh drawing](https://p.globalsources.com/IMAGES/PDT/SPEC/629/K1236190629.pdf) | read. A cap adds a little more |
| K5 Depth below the plate | 2.2 for the body, 5.2 with pins | [Kailh drawing](https://p.globalsources.com/IMAGES/PDT/SPEC/629/K1236190629.pdf) | read |

## Knobs, pots and encoders

A pot is a knob part with a start and an end. An encoder turns without end.

| What | Size in mm | Source | Status |
|---|---|---|---|
| P1 9 mm pot, body | 10 wide, 6.8 deep | [Bourns PTV09](https://www.bourns.com/docs/Product-Datasheets/PTV09.pdf) | read |
| P2 9 mm pot, shaft | 6 diameter, 15 to 30 long | [Bourns PTV09](https://www.bourns.com/docs/Product-Datasheets/PTV09.pdf) | read |
| P3 12 mm encoder, body | 12.5 x 13.4, 6.5 deep with push switch | [Bourns PEC11R](https://www.bourns.com/docs/Product-Datasheets/PEC11R.pdf) | read |
| P4 12 mm encoder, shaft | 6 diameter, thread M7 | [Bourns PEC11R](https://www.bourns.com/docs/Product-Datasheets/PEC11R.pdf) | read |
| P5 EQ knob diameter on both mixers | 16.7 | [DJM-A9](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf), [Xone:96](https://www.jpleisure.co.uk/Data/allenandheath_xone96_manual.pdf) | measured. The smaller knobs are 13 (Xone:96) and 14 (DJM-A9) |
| P6 EQ knobs, front to back, centre to centre | 32.4 (DJM-A9), 25 (Xone:96) | [DJM-A9](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf), [Xone:96](https://www.jpleisure.co.uk/Data/allenandheath_xone96_manual.pdf) | measured |
| P7 Channels, side to side, centre to centre | 43 (DJM-A9), 35 (Xone:96) | [DJM-A9](https://kulturbuero.ch/files-sg/DJM-A9_manual_EN.pdf), [Xone:96](https://www.jpleisure.co.uk/Data/allenandheath_xone96_manual.pdf) | measured |

## Screens

All are Waveshare parts. "Depth" includes the board and its 8 mm standoffs (small metal feet).

| What | Lit area | Outside | Depth | Pixels | Source | Status |
|---|---|---|---|---|---|---|
| D1 7 inch | 154.88 x 86.72 | 192.96 x 110.76 | 15 | 1024 x 600 | [drawing](https://www.waveshare.com/7inch-dsi-lcd-c.htm) | read. Depth is my estimate, copied from D2 |
| D2 7 inch, sharper | 151.8 x 95.1 | 170.18 x 104.2 | 15 | 1280 x 800 | [drawing](https://www.waveshare.com/7inch-dsi-lcd-e.htm) | read |
| D3 7.9 inch, long | 191.08 x 60.4 | 207.78 x 69.8 | 15 | 1280 x 400 | [drawing](https://www.waveshare.com/7.9inch-dsi-lcd.htm) | read. Depth is from a shop page |
| D4 8.8 inch, long | 219.88 x 55.72 | 240.5 x 68 | 16 | 1920 x 480 | [drawing](https://www.waveshare.com/8.8inch-dsi-lcd.htm) | read |
| D5 5 inch | 110.32 x 62.28 | 126.9 x 70.7 | 13 | 1280 x 720 | [drawing](https://www.waveshare.com/5inch-dsi-lcd-d.htm) | read. Depth is my estimate: 3 panel, 8 standoffs, 2 board |
| D6 Round 3.4 inch | 87.6 | 115 | 17 | 800 x 800 | [drawing](https://www.waveshare.com/3.4inch-dsi-lcd-c.htm) | read |
| D7 Round 5 inch | 127.6 | 150 | 18 | 1080 x 1080 | [drawing](https://www.waveshare.com/5inch-1080x1080-lcd.htm) | read |
| D8 Round 7 inch | 178.15 | 203.34 | 18 | 1080 x 1080 | [drawing](https://www.waveshare.com/7inch-1080x1080-lcd.htm) | read. Depth is my estimate, copied from D7 |

D3, D4 and D5 are made to stand upright (400 x 1280, 480 x 1920, 720 x 1280). The software must turn the picture.

## Holes for the ports

| What | Size in mm | Source | Status |
|---|---|---|---|
| O1 Bare USB-A | 14.5 x 7 | none | my estimate, from memory |
| O2 Bare USB-C | 9.5 x 3.6 | none | my estimate, from memory |
| O2 Free space around a USB-C plug | 16 x 10 | [Engineer's answer](https://electronics.stackexchange.com/questions/475901/what-are-the-max-overmold-dimensions-for-usb-c-plugs) | read. The USB rule is 12.35 x 6.5, but the engineer measured plugs of 13 x 7.4 |
| O3 XLR, "D size", male and female | hole 24, plate 26 x 31, 22 deep | [Neutrik female](https://www.neutrik.com/media/8392/download/nc3fd-l-1-3.pdf?v=1), [male](https://www.neutrik.com/media/8395/download/nc3md-l-1-3.pdf?v=1) | read. Depth is my estimate: 16.3 body plus the solder tags |
| O3 Other parts for the same hole, depth | [USB-A](https://www.neutrik.com/media/8974/download/nausb-w-2.pdf?v=1) 35.5, [ethernet](https://www.neutrik.com/media/8668/download/ne8fdp-3.pdf?v=1) 34.6, [6.35 jack](https://www.neutrik.com/media/8556/download/nj3fp6c-1.pdf?v=1) 29, [RCA](https://www.neutrik.com/media/8614/download/nf2d-5.pdf?v=1) 28.3 | Neutrik drawings | read. The RCA depth is the full length. Leave more space for the cable |
| O4 6.35 jack with a nut | hole 11, nut 15 | none | my estimate, from memory |
| O5 3.5 jack with a nut | hole 6.5, nut 9 | none | my estimate, from memory |
| O6 Two RCA sockets | hole 9, 14 centre to centre | none | my estimate, from memory |
| O7 Bare ethernet | 16 x 14 | none | my estimate, from memory |
| O8 Power switch | 19.3 x 12.9 | [Arcolectric](https://www.mouser.com/datasheet/2/57/arco_s_a0000242333_1-2262844.pdf) | read |

## Raspberry Pi 5

| What | Size in mm | Source | Status |
|---|---|---|---|
| B1 Board | 85 x 56, mounting holes 58 x 49 apart | [Maker's drawing](https://datasheets.raspberrypi.com/rpi5/raspberry-pi-5-mechanical-drawing.pdf) | read |
| B2 Official cooler, height | 13.7 | [Maker's drawing](https://pip-assets.raspberrypi.com/categories/993-raspberry-pi-active-cooler/documents/RP-008187-DS-1-raspberry-pi-active-cooler-mechanical-drawing.pdf) | read |
| B2 Total height with the cooler | 20 | [Case maker](https://raspberry.tips/en/3d-druck/raspberry-pi-5-case-3d-print) | my estimate, because it adds the board (1.4), the USB sockets (about 16) and the pins below (about 3). The cooler is lower than the USB sockets. Add free space for air |

## Inside the boxes of the second round

Used by [src/designs/body-parts.js](src/designs/body-parts.js) and checked by [scripts/inside.js](scripts/inside.js). The nut of N20 is checked by [scripts/fit.js](scripts/fit.js). These are the real boards I measured. They are examples: nothing is chosen or bought.

| What | Size in mm | Source | Status |
|---|---|---|---|
| N1 9 inch screen, seen from behind | glass 222.51 x 139.95, 0.7 thick. Back plate 213.38 x 131.88, its back 8.9 under the glass. Two raised parts reach 13.2 | [Maker's drawing](https://www.waveshare.com/img/devkit/LCD/9-DSI-TOUCH-B/9-DSI-TOUCH-B-details-size.jpg) | read. The back plate starts 8.08 below the upper edge of the glass, so it stays away from the back wall |
| N1 Pillars for the computer | 58 x 49.02, 16.1 under the glass, 8.8 beside the middle | the same drawing | read. How far they are below the middle (2.2) is measured on the picture. The corner pillars don't match between the picture and its numbers: I used the numbers |
| N2 Computer | board, holes and cooler: B1 and B2. The row of pins is 51 x 5 | [Maker's drawing](https://datasheets.raspberrypi.com/rpi5/raspberry-pi-5-mechanical-drawing.pdf) | my estimate for the pins below (3), the USB sockets that stick out (3) and the place of the screen cable (52 from the end) |
| N3 Sound card with two RCA sockets, player | 65 x 65.7 x 21.7 | [HiFiBerry DAC+, 3D model](https://www.hifiberry.com/wp-content/uploads/2019/07/hifiberry-dac-plus-rca-2.6.step.zip) | measured, with the sockets. The [Raspberry Pi DAC+](https://farnell.com/datasheets/4378307.pdf) has a board of 65 x 57, so it also fits |
| N4 Sound card with 8 outputs, mixer | 65 x 59 x 17.1 | [HiFiBerry DAC8x, 3D model](https://www.hifiberry.com/wp-content/uploads/2024/03/hifiberry-dac-8x.zip) | measured |
| N4 The same with a second board for 8 inputs on top | 65 x 59 x 32.3 | [HiFiBerry ADC8x](https://www.hifiberry.com/docs/data-sheets/datasheet-adc8x/) | my estimate: twice the first board, with 12 between the two. Posts of 12 are the normal length for these boards |
| N5 Power part, 12 V to 5 V, 9 A | 40.6 x 20.3 x 7.7 | [Pololu D24V90F5](https://www.pololu.com/file/0J1581/step-down-voltage-regulator-d24vxf5-dimensions.pdf) | read. I use a height of 12, my estimate with the clamps for the cables |
| N6 Power part, USB-C input | 24.5 x 20.2 x 4.9 | [HUSB238 board](https://shop.pimoroni.com/products/adafruit-usb-type-c-power-delivery-dummy-i2c-or-switchable-husb238) | shop page. It is smaller than N5, so N5 is in the model |
| N7 Board that reads the keys | 70 x 30 x 9 | [Raspberry Pi Pico](https://datasheets.raspberrypi.com/pico/pico-datasheet.pdf), 51 x 21 | my estimate: a Pico with a row of plugs around it |
| N8 Bearing of the wheel | 42 across, hole 30, 7 thick | [Bearing 61806](https://uk.rs-online.com/web/p/ball-bearings/2076957) | shop page. The holder around it (52 across, foot 72) is my estimate: 5 of metal around the bearing, and room for four screws |
| N9 Sensor of the wheel | 22 x 22 x 5 | [AS5600 board](https://docs.soldered.com/as5600/hardware/) | read. The thickness is my estimate |
| N10 Power switch, depth | 28 | none | my estimate, plus 8 for the wires |
| N11 Power socket and 6.35 jack, depth | 26 | none | my estimate, plus 8 for the wires |
| N12 Ethernet socket, depth | 21.2 | none | my estimate, plus 12 for a cable that is soldered on. A plug would need about 25, and then it hits the free air of the cooler |
| N13 Two RCA sockets, depth | 28.3 | O3 | read for another RCA socket. 18 centre to centre. The nut is 15.5 across: [REAN NYS367](https://canford.co.uk/Products/43-5066_REAN-NYS367-6-RCA-PHONO-PANEL-SOCKET-Gold-contacts-blue-ring), shop page |
| N14 Room for the plugs inside | RCA pair 30 x 12 x 38, small jacks 52 x 9 x 28, USB 30 long, screen cable 18 x 12 x 12 | none | my estimate, from memory. USB-C is 16 x 10 (O2), 25 long is my estimate |
| N15 Between two parts | at least 2 | none | my choice. Hand made boxes are easily 0.5 to 1 wrong. To a corner block 1.5 is enough, because the block is screwed in its place. To a screw 0.5 is enough |
| N16 Free air above the cooler | at least 8 | none | my estimate. Air enters the fan (28 across, 615 mm²) through the ring around it. At 8 high that ring is 700 mm², so the fan opening stays the narrowest point |
| N17 Flat cable with 40 wires, from the computer to the sound card | 50.8 wide, 0.9 thick | none | the width is 40 wires with 1.27 between them, the normal cable. The thickness is my estimate |
| N17 Its two plugs | 56 x 6.5, 8 high on the computer, 7 high under the sound card. The cable needs 3 more above the plug to bend | none | my estimate, from memory. I found no drawing. Measure a real cable before you cut metal |
| N17 Its length, along the middle wire | player 180, 182 and 224 (wheel of 124, 190 and 238). Mixer 254 | none | calculated from the drawing. Nobody has tested the sound through a cable of this length |
| N18 M3 screw with a round head | head 5.7 across, 1.65 high | [ISO 7380-1 table of a seller](https://www.aspenfasteners.com/content/pdf/Metric_ISO_7380_spec.pdf) | read |
| N18 Thread in the metal | at least 4 deep, with 0.9 of metal around it | none | my choice. 4 is 8 turns of an M3 thread. In the 4 mm sheet only 2.9 is possible |
| N19 Brackets for the panel | strip 12 wide and 2 thick, block 8 x 10 | none | my choice. They use the four corner pillars of the panel: 196 x 121.45 apart, 13.1 under the glass (the drawing of N1, read) |
| N19 Thread in those pillars | M2.5, screw 3 deep, head 4.7 across and 1.4 high | none | my estimate. The drawing of the maker doesn't say the thread. Measure it on the real panel |
| N20 Nut under a knob | 11.6 across its corners, then 0.5 of air and 1.5 for the wall of the knob | none | my estimate. The thread M7 is read (P4). So a knob needs a radius of 7.8. The smallest one here has 8.5 |
| N21 Circuit board under a key | 6 high | none | my estimate: 1.6 for the board, the rest for solder and wires |
| N22 Room to bend a cable | network cable 20 behind its own room, power cable of the computer 10 behind its plug | none | my estimate |
| N23 Corner blocks | 10 x 10, six in each box | none | my choice. The bar under the joint is 19.3 x 7, also my choice |
| N23 Wedge under the wheel bearing | 0.6 at its thin side, over the 72 of the foot | none | my choice. The sheet leans 3 degrees and the floor doesn't, so the foot needs a wedge |

## Table and screen angle

| What | Size | Source | Status |
|---|---|---|---|
| T1 DJ booth height | 900 to 1100, normal 1000 | [Rider A](https://dj-majestic.com/rider.html), [rider B](https://solunasessions.com/media/rider/soluna-technische-rider-nl.pdf) | read. A rider is the list of what a DJ asks from a club. Both ask for 1000 to 1100. Rider A says many booths are 900 |
| T2 Normal table height | 740, plus or minus 20 | [EN 527-1, table 1](https://standards.iteh.ai/catalog/standards/sist/0e67c007-d57e-40b8-a72c-9c5111795ea1/sist-en-527-1-2012) | read. The same table gives 1050 for standing work |
| T3 Screen angle, from flat | 15 to 45 degrees, best about 30 | [MIL-STD-1472H](https://everyspec.com/MIL-STD/MIL-STD-1400-1499/download.php?spec=MIL-STD-1472H.057041.pdf) for the rule, [ANSUR II](https://www.openlab.psu.edu/ansur2/) for the eyes | my estimate, because I calculated it |

How I calculated T3. Standing eyes are 1421 (small woman) to 1753 (large man) above the floor. The top of a player on a booth is at about 1110. I assumed 500 from the eyes to the screen, along the floor. The small woman then looks down at 32 degrees, and the large man at 52 degrees. The standard wants the eyes within 30 degrees of straight in front of the screen. From 28 degrees of tilt, both people are inside that limit. It never allows more than 45 degrees, so 13 is the lowest tilt. A flat screen is too flat for the small woman. The limit of 45 degrees of tilt is my choice, to keep the box low.
