# J1 · One wheel on the bench

**Can one printed part carry the rim and the axle?** In this proposal, yes. It runs in a single double-row bearing. A magnet sits in the end of the printed axle. A stationary copper electrode under the rotor is the experiment most likely to fail. If it cannot tell a light touch from a hovering hand, the design fails the scratch test.

This is a proposal for chapter 7. The [stock steel constraint](../../DECISIONS.md#wheel-stock-steel) and [one-model rule](../../DECISIONS.md#wheel-one-model) apply. The [mechanism](../../DECISIONS.md#wheel-mechanics) is open. No order, installation or physical test. The envelope of the [player layout](../player-3d/README.md) is a separate study.

## Try it

With Python 3.12, Bun and PrusaSlicer 2.7.2 on the path as `prusa-slicer`, run in this folder in a Python virtual environment:

```sh
python3 -m pip install -r requirements.txt
bun run build
python3 -m pip install playwright==1.56.0
python3 -m playwright install chromium
python3 check.py
python3 touch.py
```

Open `dist/J1.html` offline or unpack `dist/J1.zip` for the whole study. Read the [bench guide in French](GUIDE.md). [model.py](model.py) generates the assembled GLB in metres, printable STL files in mm, section profiles and selectable triangle meshes. The fit sample is separate. [catalog.js](catalog.js) links every assembly item to a supply line. [build.js](build.js) joins the model and [slicing results](slice.py) into the viewer and two CSV files. Never send these generic slicing settings to a printer as machine instructions. The script discards all tool paths.

## What was checked

On 2027-01-02, model SHA-256 `d8bb54e82a1595f9f15dc7df6b96bc402fe17b4439aac67962fa382b07824372`, based on `8a994dcf`. An early fit check caught the touch board entering the bearing tower. Moving it and widening the encoder cable exit resolved the nominal conflict. Locating the magnet in the shaft removed the rotating cap screws from its centring error. Moving the cap screws from radius 8 to 9 mm left 0.95 mm of material between the head recess and the central opening.

- The script checked all 190 pairs of solid groups for overlap below 0.0001 mm³ and compared each group with a full-turn envelope. The nominal clearance above the copper is 1.44 mm at the overlaps. The model treats the felt as rigid at contact. Thread profiles, leads, adhesive beads, bearing internals and individual board components are outside the interference test.
- The original hollow feet had no positive attachment. The finished carrier now has four transverse tie openings. The two bench rails clear the assembly and all four straight tie paths clear the feet. This checks access. Retention and resistance to tipping under a hand still need an actual bench trial.
- The original rigid adjuster transmitted changes in rotor height straight to the felt. A [stock spring](https://www.ressorts-standard.com/Ressorts/comp040.htm) now sits inside the plunger. At 0, 2.5 and 4 mm of compression, the screw and spring envelopes cleared the guide. The nominal spring forces are 0, 1.5 and 2.4 N. A 0.1 mm change in height changes the calculated load by 0.06 N with a rigid felt pad. Friction, spring end seating, sticking and actual stopping time remain unknown.
- The previous tower depth matched the nominal bearing width exactly. A shorter tower lets the tray clamp the outer race with three through bolts and recessed nuts. Inspect both seating faces, the proposed inner chamfer, the printed steps behind the heads and nuts, and the remaining gap after tightening. A successful fit says nothing about long-term creep.
- The five mounted STL files each reloaded as one closed volume, the test file as two. All six sliced in PrusaSlicer on a nominal 210 mm bed. Filament estimates and prices are in the generated files. Neither flatness nor fit follows from slicing.
- The offline Chromium check covered the five views, selecting from the model, isolating the five prints, adjusting the view and opening the budget at 375 px. It ran with WebGL disabled. The test clicked each section label and checked its anchor against the shape. Selection persisted across views. It compared HTML, GLB and printed vertices within 0.005 mm and the section areas within 0.12 mm² of fresh cuts through the GLB. The build rejects stale STL slice hashes. The viewer and both lists share a model ID. The test recomputed five scenarios and two subtotals with partial shipping from the budget rows. A first run caught a blank foot diagram. The new drawing comes from a section through the finished carrier. The test checks the four sections of wall and the rail spacing.
- Use the [AS5048A kit drawing](https://static6.arrow.com/aropdfconversion/ea4611a61e21dcdc6d1ca6ac7e3cb77797bc16b4/1089537.pdf#page=13), [chip limits](https://download.mikroe.com/documents/datasheets/AS5048A_datasheet.pdf#page=32) and [MPR121 register map](https://cdn-shop.adafruit.com/datasheets/MPR121.pdf) before the first physical trial. The shoulders start from a [same-size SKF drawing](https://docs.rs-online.com/db0c/A700000008244573.pdf). Check them against the actual [ISB bearing](https://www.isb-industries.com/wp-content/uploads/2024/06/ISB-catalogo-CUSCINETTI-e-COMPONENTI_2024_bassa.pdf#page=176).
- The AS5048A carrier now has locating pins, a circular register and two inspection windows. The script checked two perpendicular paths for a 3 × 1.3 mm plastic gauge. The possible radial clearances still add up to 0.38 mm, above the 0.25 mm target. Check alignment over a full turn and again after reassembly.
- The [board trial](../../board/SPEC.md) expects a binary AT42QT1011. J1 now uses the [ADA1982](https://www.gotronic.fr/art-module-tactile-capacitif-12-entrees-ada1982-22162.htm) to measure the filtered electrode value on an independent I²C bench. The player cannot read it yet. The [angle reader](../../board/watch/src/angle.rs) checks SPI errors and parity. It does not read magnetic diagnostics. A stale angle can therefore look like a stationary wheel. Verify field faults, hand release, power, protection and latency before using the [side-by-side test](../../screen/wheel/README.md#compare-with-a-cdj-3000).

## How much can a hovering hand change the reading?

The [field estimate](touch.py) uses a ring with the same projected area as the copper strips. It solves the axisymmetric electrostatic problem twice for each case to find the charge on the electrode with a floating plate. It approximates the palm as a grounded disc of radius 45 mm. Contact grounds the whole aluminium plate. The two assumed PETG relative permittivities are 2.0 and 2.9.

On 2027-01-02, script SHA-256 `5d1e998a1a2cf2c8a92d497cb0f5cc96c03af541fcc7fa706d523fba7af4662b` gave 5.72–5.99 pF at rest. Hover added 7.44–8.26 pF at 5 mm and 11.84–13.58 pF at 2 mm. Ideal contact added 23.21–29.13 pF. The model omits the bearing, cables, real body impedance, grounding paths and electronics. It predicts neither controller counts nor a trip threshold. A binary output alone would hide the margin. Use the [flat test](GUIDE.md#vérifier-le-principe-du-toucher) before spending time on the full rotor.

## Cost

For costs use the generated budget. It separates material used from whole packs, one-off tools, delivery estimates and missing quotes. The single-wheel basket already exceeds the target before shipping. The wire shares a supplier with the touch board, and all fasteners share another. The [spring tariff](https://www.ligne-appro.fr/pdf/tarif01.pdf) dates from 2006, so the spring carries an allowance pending a quote. Allowances, older listings, supplier stock, kit contents and delivery still need confirmation. The [budget](../../DECISIONS.md#player-budget) and [order decision](../../DECISIONS.md#wheel-order) remain in force.
