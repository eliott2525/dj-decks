# What the metal case costs

A rough price for the case of all three boxes: two players and one mixer, one of each part. Prices are without sales tax. Read on 2026-12-24.

| | First design (Plate) | Second round, wheel of 190 mm |
|---|---|---|
| All three boxes | 1000 to 3220 € | 650 to 1820 € |
| Later: a new layout for one player | 290 to 990 € | 130 to 370 € |

The second round is cheaper because nothing is milled and nothing is bent. In the first design those two steps are 480 to 1820 €. The ranges overlap, so a cheap shop for the first design can cost less than an expensive shop for the second.

**A new layout later:** for the second round you order one new flat sheet, 130 to 370 €. For the first design you order one new bent and milled plate, 290 to 990 €.

I asked no shop. These are published prices and my own estimates, so a real offer can be outside the range.

## How to repeat it

Run `bun scripts/cost.js`. It measures the models, uses the prices below and writes [src/body-page/cost.json](src/body-page/cost.json). `bun scripts/cost.js --check` adds the rows up again and compares the file.

1. **Area to buy.** Each flat piece is cut from a rectangle. Area = its width x its depth.
2. **Weight.** Area x thickness x 2.66 kg per litre, the weight of the aluminium AlMg3.
3. **Length to cut.** The outline plus the edge of every hole. I add four screw holes for each grey sheet of the second round, because the model only shows the screw heads.
4. **Skin.** The metal that is left x 2, for both sides.

| Measured | Pieces | Area to buy | Weight to buy | Length to cut |
|---|---|---|---|---|
| First, grey plates (8 mm) | 3 | 0.320 m² | 6.8 kg | 10.4 m |
| First, black body | 15 | 0.519 m² | 4.6 kg | 12.2 m |
| Second, grey sheets (4 mm) | 6 | 0.344 m² | 3.7 kg | 11.4 m |
| Second, black body | 18 | 0.613 m² | 5.6 kg | 19.0 m |

The black body of the first design is only a solid block in the model. I counted two sides, a floor and two walls around that block.

## The rows

In euros, for all three boxes.

| Part | First | Second | The range depends on |
|---|---|---|---|
| Grey metal | 42 to 53 | 23 to 65 | price per kilo from a laser shop, or a sheet that is sawn to size |
| Holes and edges of the grey metal | 450 to 1500 | 75 to 173 | first: how long the milling takes. Second: the price per metre |
| Bending | 32 to 315 | 0 | how much the shop asks for setup and programming |
| Black body | 194 to 455 | 240 to 565 | price per metre, and the work for each piece |
| Threads and handwork | 70 to 240 | 105 to 360 | hours. You can do this yourself |
| Blasting | 39 to 330 | 39 to 330 | hours, and 78 or 220 € for one hour |
| Anodising | 162 to 300 | 162 to 300 | the smallest order of the shop |
| Screws | 13 to 27 | 13 to 27 | the shop |

Anodising makes a hard, coloured skin on aluminium. Blasting makes the metal matte first.

## Prices I read

All links were read on 2026-12-24. Foreign prices use the [rates of the European Central Bank](https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml) of 2026-12-23: 1 € = 1.0678 US dollars = 0.9249 Swiss francs.

| Price | Source | Note |
|---|---|---|
| Aluminium 6.20 € per kilo, smallest order 30 € | [laserteile-online.eu](https://laserteile-online.eu/en/laser-cutting-cost) | without tax |
| 4 mm sheet cut to size, 189.59 € per m² | [metallshopper.de](https://metallshopper.de/Aluminiumblech-4mm) | without tax. I only saw it in the search result, because the page did not open. Also used for 3 mm |
| 8 mm sheet cut to size, 198.61 € per m² | an offer on ebay.de | with tax, so I divide by 1.19. I only saw it in the search result and have no lasting link. Weak source |
| 7 mm is not in stock | [stock list of Kerschgens](https://kerschgens.de/app/uploads/2024/01/Kerschgens_Liste_2022_DE_03_Bleche.pdf) | it has 4, 5, 6 and 8 mm. So the first design starts from 8 mm |
| Laser, aluminium: 1.40 to 2.40 $ per metre for 3 mm, 3 to 5 $ for 6 mm | [zemlaser.com](https://zemlaser.com/laser-cutting-cost-per-meter/) | prices in dollars, not from a European shop. I use 1.40 to 5 $ for 3 to 7 mm. A [Polish list](https://kb.pl/porady/cennik-ciecia-laserem-sprawdz-ceny-w-twoim-miescie/) gives 7 to 11 zloty (about 2 €) per metre for steel, so the size is right |
| Ten small aluminium pieces 133 francs, ten larger steel pieces 329 francs, smallest order 100 francs | [Simone, Switzerland](https://konfigurator.simone.ch/wissen/laserzuschnitt-preis) | without tax. After metal and cutting, about 10 to 20 € are left for each piece. I use that as the work for each piece: my estimate |
| Milling 70 to 120 € per hour, a simple single piece 150 to 500 € | [clean-invoice.com](https://www.clean-invoice.com/feinwerkmechanik/kosten-und-kalkulation-feinwerkmechanik) | guide prices for Germany, 2026 |
| Bending 0.50 to 5 € for each bend, setup 30 to 80 € | [futronika.de](https://www.futronika.de/news/abkanten-blech/) | |
| Bending setup 50 to 110 €, programming 50 to 95 € | [blechbearbeitung-online.de](https://blechbearbeitung-online.de/fertigungsbeispiele/abkanten/) | |
| Blasting with glass beads 78 € per hour | [prad-metall.com](http://prad-metall.com/Preise.html) | [another shop](https://www.sandstrahlservice-torschl.de/preise) asks 130 €, [a third one](https://www.strahlzentrum.de/preis-wert) from 220 € |
| Anodising 24.63 € per m² natural, 56.72 € dark. Smallest order 80.78 €. 20 % more for bent, 30 % more for machined parts | [AGRU, Austria, price list 2024](https://agru.net/fileadmin/user_upload/OBERFLAECHENTECHNIK/service/downloads/datenblaetter/Preisliste.pdf) | without tax |
| Anodising 36 to 60 € per m² natural, 48 to 95 € coloured. Smallest order 50 to 150 € | [clean-invoice.com](https://www.clean-invoice.com/galvanik/kosten-und-kalkulation-galvanik) | per m² with tax |
| 100 screws M4 x 10: 12.97 € and 25.20 francs | [RS](https://de.rs-online.com/web/p/maschinenschrauben/0190490), [SFS](https://www.sfs.ch/CH/en/dl/p/130922) | without tax, seen in the search result |

## My estimates

- The hours for blasting (0.5 to 1.5) and for handwork (1 to 2, or 1.5 to 3).
- 10 to 20 € of work for each laser piece.
- One simple milled piece = one plate of the first design. Our plates are large and have about 20 holes each, so the high end is more likely.
- The bend of the first design is very round. A normal bending tool makes a small radius. A shop may need a special tool, and that is not in the price.

## A second look

A shop for finished front plates shows [examples with prices](https://www.schaeffer-ag.de/en/products/product-gallery). Its milled and anodised plates of similar size (350 x 260 to 483 x 266, 3 mm) cost 216 to 348 € each with tax, so 182 to 293 € without. Six of them are 1090 to 1760 €. That is more than the grey sheets cost in my table, because there one shop does everything and prints the words too. If you want one shop and no trips, expect the high end or more.

## Not counted

Sales tax (19 to 20 %), postage between the shops, the wheel, knobs and keys, screens, all electronics, the feet, the printed words, and pieces that go wrong.
