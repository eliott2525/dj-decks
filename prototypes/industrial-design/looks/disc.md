# Look sheet: Disc

For the people who design the screens. Everything here is provisional.

## Idea

A heavy turned disc lies on a low dark box. The disc shines, the box disappears. On the players the four round controls sit in the four corners, and each corner of the box is a quarter circle around its control. The screen is a thin blade on a hinge behind the disc. The mixer has the same blade with only level lights on it, so three pieces of glass stand in one line.

## Screen

- Size in the model: 8.8 inch, 1920 x 480 pixels, wide side across. Lit area 219.9 x 55.7 mm. It is a long, low picture: four times as wide as it is high.
- The glass is 243 x 71 mm, so there is a black border of about 12 mm left and right, and 8 mm above and below. Corners have a radius of 5.7 mm.
- It stands at 60 degrees from flat, and you tilt it by hand. That is steeper than the 45 degrees in [SIZES.md](../SIZES.md). You look at it from about 70 to 90 cm.
- This panel is made to stand upright (480 x 1920). The software turns the picture.
- The waveform gets the full width. A list of tracks has room for about six lines, so the search needs its own idea here: for example columns next to each other.
- Nothing on the screen has to be touched. There are real controls for everything.

## Colours

| Use | Colour |
|---|---|
| Behind everything | `#050607` |
| Text, playhead | `#f4f3ee` |
| Text that matters less | `#8d949a` |
| Sound still to come | `#d3d6d8` |
| Sound already played | `#5b6167` |
| First beat of a bar | `#41c4e0` |
| Loop | `#ff9c1a` |
| Dark box, for a page or a drawing | `#45474b` |
| Aluminium disc, for a page or a drawing | `#c5c6c9` |

The lights on the box use the same meaning: amber `#ff9c1a` for Cue and loops, green `#25e06c` for Play only, warm white `#fff3df` for a function that is on. Don't use green for anything else. In and Out show ½ and 2× in amber only while a loop plays.

## Type

- B612, 400. Free (SIL Open Font License). It was made for the screens in aircraft cockpits, so it stays clear when it is small.
- Words are written like in a sentence: `Key lock`, never `KEY LOCK`.
- On the box most words are 1.8 to 2.5 mm high, and 3 to 3.6 mm on the round keys. On the screen keep the smallest text at 3 mm or more, that is 26 pixels.

## Spacing and shapes

- Steps of 4 mm on the screen, that is 35 pixels.
- Corner radius: 31 mm for the box, 22 mm for the round controls, 9 mm between them. Small keys have 3.2 mm, the blade 7 mm.
- Circles are for controls. On the screen use straight lines and square corners, so the disc stays the only big circle.
- Lines are thin: 0.25 mm on the box, 1 or 2 pixels on the screen.

## Light

- Soft light from behind on the left. The grooves of the disc turn it into two bright rays that stay still while the disc turns. The small hollow shows that it turns.
- A bright cut edge of 0.75 mm runs around every box. Without it the dark box has no shape.
- In a dark room only the screens, the level lights, the rings around Cue, Play and Loop and the small bars in the keys give light.
