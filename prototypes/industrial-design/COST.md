# What the metal case costs

A rough price for the case of all three boxes: two players and one mixer, one of each part. Prices are without sales tax. I read them on 2026-12-24. I asked no shop, so a real offer can be outside every range here.

<!-- answer: written by scripts/cost.js -->
| | First design (Plate) | Second round, wheel of 190 mm |
|---|---|---|
| Way 1: the cheapest shop for each step | 770 to 3130 € | 850 to 2680 € |
| Way 2: one shop makes the grey sheets, finished | no price found | 1650 to 3430 € |
| Later: a new layout for one player (way 1) | 180 to 850 € | 140 to 360 € |
<!-- end -->

**The second round is not clearly cheaper to make once.** The two ranges in way 1 are almost the same. An earlier version of this page said that the second round was cheaper. That was unfair: it priced milling for the first design and a laser for the second. A laser cuts flat metal with light, and it can cut both.

**What is really different:**

- **The bend.** The first design needs one bend in each plate, 32 to 315 €. The second round has no bend.
- **The risk.** The bend is very round, with a radius of 83 mm, and a normal bending tool makes a much smaller one. The large holes begin 3 mm from the bend. A [published rule](https://www.3ds.com/de/make/solutions/blog/bending-sheet-metals-basics) asks for at least 2.5 times the thickness, so 20 mm. Closer holes can lose their shape. Then a shop must cut them after the bend with a milling machine. I count 0 to 450 € for that.
- **A new layout.** If you move a key later, the second round needs one flat sheet: 140 to 360 €. The first design needs one bent plate: 180 to 850 €. The cheap ends are close. The first design has more that can go wrong.
- **More parts.** The second round has more pieces, more outline to make soft and more screws. That costs about as much as the bend saves.

**Two ways to buy:**

- **Way 1:** you go to the cheapest shop for each step and carry the parts between them. My price also pays someone for the soft edges and the threads. If you do those two steps yourself, you save that money.
- **Way 2:** one shop makes the six grey sheets, cut, coloured and with the words printed. They cost 1080 to 1760 €. The black body still comes from way 1. The words are not in the price of way 1. For the first design I found no price: the shop's examples show no bent plate and no large plate of 8 mm.

## The wheels are not in these prices

The two wheels could cost as much as the whole case: **500 to 1880 €**. This is a very rough estimate.

- Two discs of 190 mm with a fluted ring: 320 to 1200 €. Fluted means that it has small grooves for your fingers. I count 4 to 8 hours for both.
- Two bearing holders with a wedge of 3 degrees: 180 to 680 €. I count 2 to 4 hours for both.

A lathe makes round parts: the metal turns and a tool cuts it. One hour costs 60 to 120 €, and preparing the machine costs 30 to 90 € ([clean-invoice.com](https://www.clean-invoice.com/feinwerkmechanik/kosten-und-kalkulation-feinwerkmechanik)). I count two preparations for each pair, and a little metal. The hours and the metal are my estimates.

I found no public price for a disc like this. The nearest is an example from [Get It Made](https://get-it-made.co.uk/resources/how-much-does-cnc-machining-cost): one milled aluminium part, 122 mm wide and 50 mm high, costs 252 pounds, about 301 €. Four parts at that price are about 1200 €, inside my range.

## How to repeat it

Run `bun scripts/cost.js`. It measures the models, uses the prices below, and writes [src/body-page/cost.json](src/body-page/cost.json) and the tables on this page. `bun scripts/cost.js --check` changes nothing. It compares both files with a fresh calculation, including the amounts in the text.

1. **Area to buy.** Each flat piece is cut from a rectangle. Area = its width x its depth.
2. **Weight.** Area x thickness x 2.66 kg per litre, the weight of the aluminium AlMg3.
3. **Length to cut.** The outline plus the edge of every hole. I add four screw holes for each grey plate and sheet, in both designs, because the models only show the screw heads.
4. **Skin.** The metal that is left x 2, for both sides.

<!-- measured: written by scripts/cost.js -->
| Measured | Pieces | Area to buy | Weight to buy | Length to cut |
|---|---|---|---|---|
| First, grey plates (8 mm) | 3 | 0.320 m² | 6.8 kg | 10.4 m |
| First, black body | 15 | 0.519 m² | 4.6 kg | 15.0 m |
| Second, grey sheets (4 mm) | 6 | 0.344 m² | 3.7 kg | 11.4 m |
| Second, black body | 18 | 0.624 m² | 5.7 kg | 19.1 m |
<!-- end -->

The black body of the first design is only a solid block in the model. I counted two sides, a floor and two walls around that block. It gets the air holes that the model shows, and the sockets and body screws of the second round. That gives 90 and 102 screws.

## The rows of way 1

In euros, for all three boxes.

<!-- rows: written by scripts/cost.js -->
| Part | First | Second | How |
|---|---|---|---|
| Grey metal | 42 to 53 € | 23 to 65 € | First: 0.32 m² of 8 mm plate. Second: 0.34 m² of 4 mm sheet. |
| Laser for the grey metal | 59 to 256 € | 75 to 227 € | First: 3 thick plates, 10.4 m to cut. Second: 6 thin sheets, 11.4 m to cut. |
| Bending | 32 to 315 € | 0 € | First: one bend in each of the three plates. Second: nothing is bent. |
| Milling after the bend | 0 to 450 € | 0 € | First: large holes lie close to the bend and can lose their shape. Low: the shop bends the finished plate. High: it cuts these holes after the bend. Second: nothing is milled. |
| Soft edges on the grey metal | 45 to 155 € | 68 to 232 € | My estimate of the time: 10 to 20 minutes for each metre. First 3.9 m, second 5.8 m. |
| Black body | 198 to 539 € | 243 to 674 € | Flat pieces from the laser: 15 for the first, 18 for the second. |
| Blocks and threads | 188 to 696 € | 214 to 792 € | My estimate of the time: 1.5 to 3 minutes for each screw with its thread, 1 to 3 minutes to saw each block or bracket. First 90 screws and 26 blocks, second 102 and 30. |
| Blasting | 39 to 330 € | 39 to 330 € | My estimate of the time: half an hour to one and a half hours for the grey metal. |
| Anodising | 162 to 300 € | 162 to 300 € | Two colours, so two orders. The smallest order of the shop costs more than the metal in it. |
| Screws | 13 to 27 € | 26 to 54 € | Boxes of 100 small steel screws. |
| **Together, rounded** | **770 to 3130 €** | **850 to 2680 €** |  |
<!-- end -->

Anodising makes a hard, coloured skin on aluminium. Blasting makes the metal matte first.

**Does anything need milling?** I looked at both models. Every hole goes through the metal, and there is no step, no pocket and no sunk screw. So a laser can cut every outline. Both designs have a rounded top edge: 1.8 mm on the first, 0.7 mm on the second. A laser leaves a sharp edge, so both have a row for soft edges.

## Prices I read

All links were read on 2026-12-24. Foreign prices use the [rates of the European Central Bank](https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml) of 2026-12-23: 1 € = 1.0678 US dollars = 0.9249 Swiss francs = 0.8367 pounds = 4.4325 zloty.

| Price | Source | Note |
|---|---|---|
| Aluminium 6.20 € per kilo, smallest order 30 € | [laserteile-online.eu](https://laserteile-online.eu/en/laser-cutting-cost) | without tax. It cuts AlMg3 up to 12 mm |
| 4 mm sheet cut to size, 189.59 € per m² | [metallshopper.de](https://metallshopper.de/Aluminiumblech-4mm) | without tax. I only saw it in the search result, because the page did not open. Also used for 3 mm |
| 8 mm sheet cut to size, 198.61 € per m² | an offer on ebay.de | with tax, so I divide by 1.19. I only saw it in the search result and have no lasting link. Weak source |
| 7 mm is not in stock | [stock list of Kerschgens](https://kerschgens.de/app/uploads/2024/01/Kerschgens_Liste_2022_DE_03_Bleche.pdf) | it has 4, 5, 6 and 8 mm. The first design is drawn 7 mm thick, so I take 8 mm |
| Laser, aluminium, per metre: 1.40 to 2.40 $ for 3 mm, 3 to 5 $ for 6 mm, 6 to 10 $ for 10 mm | [zemlaser.com](https://zemlaser.com/laser-cutting-cost-per-meter/) | weak source for us: from China, for batches of many parts, material included. See below |
| Laser, stainless steel of 3 mm: 5.80 to 7.00 zloty per metre | [kb.pl, Poland](https://kb.pl/porady/cennik-ciecia-laserem-sprawdz-ceny-w-twoim-miescie/) | without tax. Only to compare. The list has no price for aluminium |
| Ten small aluminium pieces 133 francs, ten larger steel pieces 329 francs, smallest order 100 francs | [Simone, Switzerland](https://konfigurator.simone.ch/wissen/laserzuschnitt-preis) | without tax. After metal and cutting, about 10 to 20 € are left for each piece. I use that as the work for each piece: my estimate |
| Milling 70 to 120 € per hour, turning 60 to 120 €, preparing the machine 30 to 90 € | [clean-invoice.com](https://www.clean-invoice.com/feinwerkmechanik/kosten-und-kalkulation-feinwerkmechanik) | guide prices for Germany, 2026. I also use the milling hour for handwork |
| Bending 0.50 to 5 € for each bend, setup 30 to 80 € | [futronika.de](https://www.futronika.de/news/abkanten-blech/) | |
| Bending setup 50 to 110 €, programming 50 to 95 € | [blechbearbeitung-online.de](https://blechbearbeitung-online.de/fertigungsbeispiele/abkanten/) | |
| Blasting with glass beads 78 € per hour | [prad-metall.com](http://prad-metall.com/Preise.html) | [another shop](https://www.sandstrahlservice-torschl.de/preise) asks 130 €, [a third one](https://www.strahlzentrum.de/preis-wert) from 220 € |
| Anodising 24.63 € per m² natural, 56.72 € dark. Smallest order 80.78 €. 20 % more for bent, 30 % more for machined parts | [AGRU, Austria, price list 2024](https://agru.net/fileadmin/user_upload/OBERFLAECHENTECHNIK/service/downloads/datenblaetter/Preisliste.pdf) | without tax |
| Anodising 36 to 60 € per m² natural, 48 to 95 € coloured. Smallest order 50 to 150 € | [clean-invoice.com](https://www.clean-invoice.com/galvanik/kosten-und-kalkulation-galvanik) | per m² with tax |
| 100 screws M4 x 10: 12.97 € and 25.20 francs | [RS](https://de.rs-online.com/web/p/maschinenschrauben/0190490), [SFS](https://www.sfs.ch/CH/en/dl/p/130922) | without tax, seen in the search result |
| Finished front plates, 350 x 260 to 483 x 266, 3 mm: 216 to 348 € each | [Schaeffer, examples with prices](https://www.schaeffer-ag.de/produkte/produktgalerie) | with tax, so I divide by 1.19. Milled, coloured, with words. Our sheets are smaller but 4 mm thick |

**The laser price.** I searched for a European price per metre for aluminium, in several languages, and found none. So I kept the Chinese list and doubled its high end. For stainless steel of 3 mm, the Chinese list says 1.20 to 2.00 $ and the Polish list says about the same. Some towns in Poland ask up to 13.70 zloty, which I saw only in a search result. That is 1.65 times the highest Chinese price, so doubling covers it. For 3 and 4 mm I use the price of 3 mm up to double the price of 6 mm. For 8 mm I use 6 mm up to double 10 mm.

## My estimates

- 10 to 20 € of work for each laser piece.
- The doubled high end of the laser price.
- 10 to 20 minutes for each metre of soft edge, 1.5 to 3 minutes for each screw with its thread, 1 to 3 minutes to saw each small block or bracket that takes the screws, and 0.5 to 1.5 hours for blasting.
- The number of blocks. The script counts them in the model of the second round. If none is drawn, it takes one for each screw of a grey sheet. The first design gets as many for each screw.
- One hour for each plate if its holes must be milled after the bend, plus one preparation of the machine.
- The hours for the wheels.
- The normal price for bending. A special tool for the very round bend of the first design can cost more, and I have no price for it.

## Not counted

The turned wheels, sales tax (19 to 20 %), postage between the shops, knobs and keys, screens, all electronics, the feet, the printed words in way 1, and pieces that go wrong.
