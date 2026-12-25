# The drawing of the window

Open [index.html](index.html) in a browser and choose a picture at the bottom right. `#tempo` in the address opens one. Most of them are also in [pictures](pictures/), at 1440 by 900, and a few at 1180 and 1728 wide. Everything can be tried with the mouse and the keys. The songs are invented.

The shared pieces are in [base.css](../base.css). [pieces.js](pieces.js) has the HTML of each one, and what hands and keys do with it: copy what you need. [drawing.css](drawing.css) has the places of the pieces, which belong into the CSS of your own part.

## Rules

1. Black means on, held, or the next thing to do. A dialog has one `.main` button. There is no red: trouble is an `.alarm`, and the answer stands beside it.
2. Blue is only for the place in the song, a place that takes the songs in the hand, and the frame around what the keys work on.
3. Text is `--ink`, `--soft` or `--faint`. All three have 4.5 to 1 or more on white and on the greys, so don't make text paler with `opacity`, except when it is switched off.
4. Nothing moves under a hand. Work in the sidebar has the same height as its button. Only Effects makes a line of its own, because everything stays reachable while it is open.
5. One `.pop` is open at a time. Escape and a click elsewhere close it, and the keys go back to its button. On a deck it opens down from the right edge: the blue line stays in the picture, and deck B covers only the list.
6. A narrow window puts the tools of a deck on two lines, and loses only the word “tempo”. The title keeps at least 100 pixels.
7. What can't be used now is switched off and says why, in its line or its `title`.

## Classes

| Class | For |
|---|---|
| `.icon`, `.icon.small` | Line drawings, 18 or 12 pixels. The paths are in `pieces.js` |
| `.main`, `.quiet`, `.bare` | The next thing to do, a button without a ground, a button with only an icon |
| `.set` | Buttons that belong together: jump, loop, slower and faster |
| `.seg` | One of a few views. The chosen one is white |
| `.held`, `.opens` | A button while a hand holds it, and one whose `.pop` is open |
| `.switch` | On or off, with `role="switch"`: quantize |
| `.turn` with `.knob` | A knob with its name. `--turn` from -1 to 1. `.on` makes it black: a filter that is on, a band that is off. `.letter` is the gain, with the letter of the deck in it |
| `.fader`, `.slide` | The upright and the flat slider. `--is` from 0 to 1. `.slide.middle` has a mark in the middle |
| `.level`, `.level.hot` | How loud a deck is before its slider, `--is`. `.hot` is too loud |
| `.pop`, `.pop.up` | What opens at a button, below or above it |
| `.entry`, `.far`, `.grow` | One line of a `.pop`: words on the left, a control on the right |
| `.choice` | One of several, with a line that says what it means: outputs, what the headphones hear |
| `.alarm` | Something went wrong or needs an answer |
| `body.more`, `.drawer` | The second line of the top bar, for the effects |
| `.job` with `.line` | Work that takes a while: its name, how far, Stop. `--is` from 0 to 1 |
| `.fact` | A number on a deck that is a button: BPM and key |
| `.menu` | What + or the right button opens |
| `.dialog`, `.tick` | A dialog, and several of many inside it |
| `.nothing` | A place without songs, with what to do next |
| `.note` | What a song still needs, behind its artist |

## Keys of a slider or knob

Arrows make a step, with ⌥ a tenth of it. Home and End go to the ends. Backspace and a double click go to the middle, or to the usual place.

## Look and check

```bash
python mac/window/drawing/look.py <folder> 1180x760
```

It needs Playwright. It makes every picture, measures the contrast of all text, looks for buttons that are covered or outside the window, and tries the keys.
