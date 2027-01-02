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
```

Open `dist/J1.html` offline or unpack `dist/J1.zip` for the whole study. Read the [bench guide in French](GUIDE.md). [model.py](model.py) generates the assembled GLB in metres, printable STL files in mm, section profiles and selectable triangle meshes. The fit sample is separate. [catalog.js](catalog.js) links every assembly item to a supply line. [build.js](build.js) joins the model and [slicing results](slice.py) into the viewer and two CSV files. Never send these generic slicing settings to a printer as machine instructions. The script discards all tool paths.

## What was checked

On 2027-01-02, model SHA-256 `204fa6ebba9a3277b7da9f5df2ba0e76d59f0304c2179fc58c685d8c33a3de30`, based on `8a994dcf`. An early fit check caught the touch board entering the bearing tower. Moving it and widening the encoder cable exit resolved the nominal conflict. Locating the magnet in the shaft removed the rotating cap screws from its centring error. Moving the cap screws from radius 8 to 9 mm left 0.95 mm of material between the head recess and the central opening.

- The script checked all 153 pairs of solid groups for overlap below 0.0001 mm³ and compared each group with a full-turn envelope. The nominal clearance above the copper is 1.44 mm at the overlaps. The felt just touches. Thread profiles, leads, adhesive beads, bearing internals and individual board components are outside the interference test.
- The original hollow feet had no positive attachment. The finished carrier now has four transverse tie openings. The two bench rails clear the assembly and all four straight tie paths clear the feet. This checks access. Retention and resistance to tipping under a hand still need an actual bench trial.
- The five mounted STL files each reloaded as one closed volume, the test file as two. All six sliced in PrusaSlicer on a nominal 210 mm bed. Filament estimates and prices are in the generated files. Neither flatness nor fit follows from slicing.
- The offline Chromium check covered the four views, selecting from the model, isolating the five prints, adjusting the view and opening the budget at 375 px. It ran with WebGL disabled. The check matched the part IDs in both views and the CSV and recomputed five scenarios and two subtotals with partial shipping from the budget rows. A first run caught a blank foot diagram. The new drawing comes from a section through the finished carrier. The test checks the four sections of wall and the rail spacing.
- Use the [AS5048A kit drawing](https://static6.arrow.com/aropdfconversion/ea4611a61e21dcdc6d1ca6ac7e3cb77797bc16b4/1089537.pdf#page=13), [chip limits](https://download.mikroe.com/documents/datasheets/AS5048A_datasheet.pdf#page=32) and [external electrode instructions](https://learn.sparkfun.com/tutorials/at42qt101x-capacitive-touch-breakout-hookup-guide/all) before the first physical trial. The shoulders start from a [same-size SKF drawing](https://docs.rs-online.com/db0c/A700000008244573.pdf). Check them against the actual [ISB bearing](https://www.isb-industries.com/wp-content/uploads/2024/06/ISB-catalogo-CUSCINETTI-e-COMPONENTI_2024_bassa.pdf#page=176).
- The [board trial](../../board/SPEC.md) assumes the same sensor types. The wires, protection, power and fault recovery remain unqualified. The [touch controller](https://ww1.microchip.com/downloads/en/devicedoc/40001947a.pdf) must work through a moving dielectric with a floating plate. Check false stops, hover, missed touches and latency before using the [side-by-side test](../../screen/wheel/README.md#compare-with-a-cdj-3000).

For costs use the generated budget. It separates material used from whole packs, one-off tools, delivery estimates and missing quotes. The single-wheel basket already exceeds the target before shipping. The wire shares a supplier with the touch board, and all fasteners share another. Allowances, older listings, supplier stock, kit contents and delivery still need confirmation. The [budget](../../DECISIONS.md#player-budget) and [order decision](../../DECISIONS.md#wheel-order) remain in force.
