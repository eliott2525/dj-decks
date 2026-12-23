# Look sheet: Plate

For the people who design the screens. Everything here is provisional.

## Idea

One plate of grey aluminium, bent once. Nothing is decorated. The screen is a dark window in that plate, exactly as wide as the wheel below it.

## Screen

- Size in the model: 8 inch, 1280 x 800 pixels, wide side across. Lit area 172 x 108 mm, worked out from 8 inch and 16:10. The drawing of a [real one](https://www.waveshare.com/8-dsi-touch-a.htm) gives 172.82 x 108.24 mm, but doesn't say if that is the lit area or the opening in the border. The team that designs the screens read it there. A 7 inch one with the same pixels also fits: 151.8 x 95.1 mm.
- The glass is 190 x 116 mm, so there is a black border of about 9 mm left and right, and 4 mm above and below. Corners have a radius of 5 mm.
- It leans 21 degrees towards you. You look at it from about 60 cm.
- Nothing on the screen has to be touched. There are real controls for everything.

## Colours

| Use | Colour |
|---|---|
| Behind everything | `#0a0b0c` |
| Text, playhead | `#f2f2ee` |
| Text that matters less | `#8b8f94` |
| Sound still to come | `#c9ccd0` |
| Sound already played | `#5d6166` |
| First beat of a bar | `#ff5a36` |
| Loop | `#ff9c1a` |
| Aluminium, for a page or a drawing | `#b2b4b6` |

The lights on the box use the same meaning: amber `#ff9c1a` for Cue and loops, green `#25e06c` for Play only, warm white `#fff3df` for a function that is on. Don't use green for anything else.

## Type

- Hanken Grotesk, 500 for words and 600 for numbers. Free (SIL Open Font License).
- Words are written like in a sentence: `Key lock`, never `KEY LOCK`.
- On the metal the words are 2.1 to 2.9 mm high. On the screen keep the smallest text at 3 mm or more, that is 22 pixels.

## Spacing and shapes

- Steps of 4 mm on the screen, that is 30 pixels.
- Corner radius: 16 mm for the box, 4 mm for keys, 5 mm for the glass. Inside the screen use 2 mm or none.
- Lines are thin: 0.25 mm on the metal, 1 or 2 pixels on the screen.
- No boxes around things, no gradients, no shadows. Space separates them.

## Light

- Soft light from behind on the left. The metal is matte, so the screen is the only thing with hard contrast.
- In a dark room only the screen, the rings around Cue and Play and the small bars in the keys give light.
