# Build one rough player

A printable manual in steps, from the first cable on a table to a closed box, with the wiring diagrams and a shopping list. **Nobody has built this player.** Every size and every drawing comes from a model on a computer. No part was bought, cut, printed or connected.

![The finished player, as the model shows it](out/drawings/cover.svg)

**[Open the manual (PDF, A4)](out/manual.pdf)** and the [shopping list](SHOPPING.md).

## What to know first

- The cheapest check costs nothing: a box of paper and card at full size. It is on the page "Before you buy anything".
- A red block in a step says stop. It names something that nobody knows yet, or a part that has not been drawn. Do not guess there.
- The box cannot be finished today. The board that carries the Pico and the six plugs, the bracket of the music sockets, the copper of the small board under Browse, and the clip of the flat cable have not been drawn.
- The total in the shopping list leaves out the metal, the prints and the angle sensor, because nobody has given a price for them.

- It is drawn from the 3D model at revision `3a4aa8f1` (`hardware/player`). The cover says which one. One person who didn't write the manual read an earlier version and found 37 faults. They are repaired, and nobody has read it again from the start.

## The files

| File | What it holds |
|---|---|
| [steps.ts](steps.ts) | every step: parts, tools, which way round, what should happen, how to go back, and what its drawing shows |
| [stops.ts](stops.ts) | what is not known yet, and the table of sizes to measure before metal is ordered |
| [wiring.ts](wiring.ts) | every wire on the breadboard, at the plugs and from box to box |
| [shop.ts](shop.ts) | the shopping list with prices and links, the tools, and what to try before the first order |
| [parts.ts](parts.ts) | the name and count of each part. It reads the lists of the box, the wheel and the 3D model |
| [draw.py](draw.py) | the 3D drawings, from the model in `hardware/player` |
| [flat.ts](flat.ts) | the flat drawings: the table, the breadboard, the wiring diagrams |
| [write.ts](write.ts) | the page and `SHOPPING.md` |
| [check.ts](check.ts) | looks for mistakes, and plants some on purpose to see if it finds them |
| [see-board.py](see-board.py) | shows what the keys, the slider and the wheel send. For the player's computer |

## Make it again

After a change in the 3D model or in one of these files:

```sh
uv run --with cadquery==2.8.0 --with pillow --with scipy hardware/manual/draw.py   # all drawings. Add numbers, 4.5 5.3, for a few
bun hardware/manual/write.ts                                                       # out/manual.html and SHOPPING.md
bun hardware/manual/check.ts
google-chrome --headless --no-pdf-header-footer --print-to-pdf=hardware/manual/out/manual.pdf hardware/manual/out/manual.html
```

The 3D model must be in `hardware/player`, or give its place with `--player` and its commit with `--revision`. The check fails when a drawing was made from another model than the parts list.

## What the check looks at

- Each part is taken once, in the count of the lists, and it is on the shopping list before the step that needs it. The same for every tool.
- Each new part of a step has its number in the drawing, with the right count.
- Each wire is followed from the pin table of the button board's program, through the breadboard or the plug, to its part.
- Each cable has the length and the two ends of the plan of the inside.
- Each step says which way round, what should happen, and how to go back.

It cannot see if a hand reaches a screw, if a cable bends as we think, or if a bought part is as large as its shop page says.
