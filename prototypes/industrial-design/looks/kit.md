# Look sheet: Kit

For the people who design the screens. Everything here is provisional.

## Idea

One small box, built three times from flat parts. Every control takes whole cells of a 24 mm grid, and the grid runs on through the three boxes. At the back, one strip of dark glass leans towards you: the two screens at the sides, the level lights in the middle.

## Screen

- Size in the model: 7.9 inch, 1280 x 400 pixels, wide side across. Lit area 191 x 60 mm.
- The part is made to stand upright (400 x 1280). The software must turn the picture.
- It lies behind a strip of glass of 252 x 79 mm. The glass goes on after the picture, so don't draw a frame. Use the same black at the edges.
- It leans 30 degrees towards you.
- The picture is wide and low. Put the sound in one long line, and the words in one row above it. Never stack more than three rows.
- The two players are mirrored, but the picture is not: time always runs from left to right.
- Nothing on the screen has to be touched. There are real controls for everything.

## Colours

| Use | Colour |
|---|---|
| Behind everything | `#08090a` |
| Text, playhead | `#f4f0e6` |
| Text that matters less | `#8f8b82` |
| Sound still to come | `#d6d1c5` |
| Sound already played | `#5b5953` |
| First beat of a bar | `#ff5a32` |
| Loop | `#ffbe1f` |
| Painted metal, for a page or a drawing | `#dbd9d3` |

On the metal, each accent has one meaning:

- Red `#d64d2c`: what the room hears. The whole Play key, and a line on the two volume sliders and the Master knob.
- Blue `#6d9bff`: getting ready. Cue and everything for the headphones. It is a light or a line, never a whole key.
- Yellow `#cf9a2c`: loops and effects. The loop knob, and the lights of loops and effects.

A function that is on has a warm white light, `#fff3df`. The screen adds one use of red, the first beat of a bar. Don't add a fourth accent.

## Type

- Barlow Semi Condensed, 500 for words and 600 for numbers. Free (SIL Open Font License).
- Words are written like in a sentence: `Key lock`, never `KEY LOCK`.
- On the metal the words are 2.4 to 3 mm high, 5 mm for `Cue`. On the screen keep the smallest text at 3 mm or more, that is 20 pixels.

## Spacing and shapes

- One cell is 24 mm, that is 161 pixels. Use a quarter of a cell, 40 pixels, as the step on the screen.
- The right edge of the picture on player A is in line with the keys below it. On player B it is the left edge.
- Corner radius: 2.6 mm for keys, 1.5 mm for the metal sheets. Inside the screen use none.
- Small crosses mark the corners of the grid on the metal. Leave them out on the screen.

## Light

- The paint and the keys are matte. The wheel and the glass are the only shiny parts.
- In a dark room the screens, the level lights, the ring around Play or Cue and the small bars in the keys give light.
