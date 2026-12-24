# Files to print

Made by `build.py`. Don’t change this file by hand. All lengths in mm.

Weights are for solid plastic (PETG), so a real print is lighter. Everything fits on a bed of 180 x 180, and nothing needs support. The widest place that the printer has to bridge is 7.3 mm.

## First: the samples

Print one of each. Notches tell them apart: one notch is the smallest number.

| Part | What | Numbers to choose from | How many | Size as printed | Grams each |
|---|---|---|---|---|---|
| Q1 | Seat ring | [24.0](out/1-samples/Q1-seat-ring-24.0.stl), [24.1](out/1-samples/Q1-seat-ring-24.1.stl), [24.2](out/1-samples/Q1-seat-ring-24.2.stl), [24.3](out/1-samples/Q1-seat-ring-24.3.stl), [24.4](out/1-samples/Q1-seat-ring-24.4.stl) | one of each | 34 x 34 x 6 | 3.4 |
| Q2 | Peg | [11.7](out/1-samples/Q2-peg-11.7.stl), [11.8](out/1-samples/Q2-peg-11.8.stl), [11.9](out/1-samples/Q2-peg-11.9.stl), [12.0](out/1-samples/Q2-peg-12.0.stl), [12.1](out/1-samples/Q2-peg-12.1.stl) | one of each | 20 x 20 x 11 | 2.1 |
| Q3 | Collar | [34.2](out/1-samples/Q3-collar-34.2.stl), [34.3](out/1-samples/Q3-collar-34.3.stl), [34.4](out/1-samples/Q3-collar-34.4.stl) | one of each | 37 x 37 x 6 | 3.1 |
| Q4 | Nut tile | [file](out/1-samples/Q4-nut-tile.stl) | 1 | 48 x 28 x 6 | 9 |

## The mount

Of P1, P2 and P3 you print one, with the number that your samples gave you.

| Part | What | Numbers to choose from | How many | Size as printed | Grams each |
|---|---|---|---|---|---|
| P1 | Plate with the lower seat | [24.0](out/2-mount/P1-plate-with-the-lower-seat-24.0.stl), [24.1](out/2-mount/P1-plate-with-the-lower-seat-24.1.stl), [24.2](out/2-mount/P1-plate-with-the-lower-seat-24.2.stl), [24.3](out/2-mount/P1-plate-with-the-lower-seat-24.3.stl), [24.4](out/2-mount/P1-plate-with-the-lower-seat-24.4.stl) | 1 (you choose) | 100 x 100 x 12.5 | 52.6 |
| P2 | Cup with the upper seat | [24.0](out/2-mount/P2-cup-with-the-upper-seat-24.0.stl), [24.1](out/2-mount/P2-cup-with-the-upper-seat-24.1.stl), [24.2](out/2-mount/P2-cup-with-the-upper-seat-24.2.stl), [24.3](out/2-mount/P2-cup-with-the-upper-seat-24.3.stl), [24.4](out/2-mount/P2-cup-with-the-upper-seat-24.4.stl) | 1 (you choose) | 60 x 60 x 7.8 | 22.7 |
| P3 | Holder of the angle chip | [34.2](out/2-mount/P3-holder-of-the-angle-chip-34.2.stl), [34.3](out/2-mount/P3-holder-of-the-angle-chip-34.3.stl), [34.4](out/2-mount/P3-holder-of-the-angle-chip-34.4.stl) | 1 (you choose) | 37 x 37 x 13.1 | 9.5 |
| P4 | Shim | [0.2 again](out/2-mount/P4-shim-0.2-again.stl), [0.2](out/2-mount/P4-shim-0.2.stl), [0.4](out/2-mount/P4-shim-0.4.stl) | one of each | 37 x 37 x 0.2 | 0.1 |
| P5 | Arm | [file](out/2-mount/P5-arm-print-4.stl) | 4 | 65.5 x 20 x 9 | 12.2 |

## Only for the test

Not used in the player. Of P7 you print one.

| Part | What | Numbers to choose from | How many | Size as printed | Grams each |
|---|---|---|---|---|---|
| P6 | Leg | [file](out/3-test/P6-leg-print-4.stl) | 4 | 17 x 14 x 25 | 6.7 |
| P7 | Test axle | [11.7](out/3-test/P7-test-axle-11.7.stl), [11.8](out/3-test/P7-test-axle-11.8.stl), [11.9](out/3-test/P7-test-axle-11.9.stl), [12.0](out/3-test/P7-test-axle-12.0.stl), [12.1](out/3-test/P7-test-axle-12.1.stl) | 1 (you choose) | 60 x 60 x 24 | 13 |
| P8 | End cap of the test axle | [file](out/3-test/P8-end-cap-of-the-test-axle.stl) | 1 | 15 x 15 x 2.1 | 0.4 |
| P9 | Test bar | [file](out/3-test/P9-test-bar.stl) | 1 | 190 x 12 x 13.5, put it slanted | 34.3 |
| P10 | Stand-in for the sensor board | [file](out/3-test/P10-stand-in-for-the-sensor-board.stl) | 1 | 20 x 15 x 2.8 | 0.6 |
| P11 | Post | [file](out/3-test/P11-post.stl) | 1 | 16 x 12 x 39 | 9.3 |

## Screws

Button heads (ISO 7380) unless it says countersunk (ISO 10642). Each screw has a normal nut, 2.4 high for M3 and 3.2 for M4. G3 is counted once: arms and legs use the same eight. The brake B5 is only for the player.

| No | What |
|---|---|
| G1 | 4 x M3 x 10 for the cup, with nuts |
| G2 | 4 x M3 x 16 for the holder, with nuts |
| G3 | 8 x M3 x 10 for the arms, with nuts |
| G4 | 4 x M4 x 14, countersunk, the same as M2, with nuts |
| G5 | 1 x M4 x 40, countersunk, through the test axle, with nuts |
| G6 | 1 x nut M4 for the brake B5. It goes into the foot of the cup, from below |
| S5 | 2 x M3 x 5, countersunk, with thin nuts 1.8 high: the same as in the wheel, for the sensor board |
