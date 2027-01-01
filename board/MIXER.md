# The board behind the mixer's knobs

**A small board of its own reads the knobs, the sliders and the buttons of the mixer, and tells the mixer over one USB cable. It works as [the button board](SPEC.md) of the player does.**

This is the contract between the board and the mixer for chapters 9 and 10 of the [roadmap](../ROADMAP.md). It is written ahead of them, as a proposal: no part is bought, and nothing here has touched a real knob.

| Folder | What is for this board |
|---|---|
| [`message/src/mixer/`](message/src/mixer/message.rs) | The bytes, and `Reader`, which turns them into news. For the board and for the mixer |
| [`mixer-watch/`](mixer-watch/src/board.rs) | The whole board without its chip: the knobs, the buttons, the lights, the display and the pin table |
| [`mixer-firmware/`](mixer-firmware/src/main.rs) | The program for the Raspberry Pi Pico 2: joins the chip to `mixer-watch/` |
| [`emulator/run-mixer.ts`](emulator/run-mixer.ts) | The chip and everything around it, pretended |

What the mixer does with the news is in [the hands](../mixer/SPEC.md#the-hands), and the program that opens the cable in [`mixer/program`](../mixer/program/README.md).

> **Two-channel prototype.** The [default mixer layout](../chapters/01-what-the-deck-does/README.md#on-the-mixer) follows the [channel decision](../DECISIONS.md#mixer-layout), [EQ and Send](../DECISIONS.md#mixer-eq) and [echo tempo](../DECISIONS.md#mixer-tempo). The channel count, EQ, effects controls and manual tempo options below describe the current prototype.

## What is on the panel

| Kind | How many | Which |
|---|---|---|
| Knob with a click in the middle | 10 | Gain, High, Mid, Low and Filter, for A and for B |
| Knob with two ends | 4 | Main volume, Blend, Headphones volume, `LEVEL/DEPTH` |
| Slider | 2 | A and B |
| Knob without ends, with clicks | 1 | `TIME` of the effect |
| Button | 6 | Cue A, Cue B, `ON/OFF`, `TAP`, `BEAT ◀`, `BEAT ▶` |
| Turning switch | 2 | Which effect (6 places, 2 of them used), which channel (3) |
| Light | 64 | One each in Cue A, Cue B and `ON/OFF`. Four columns of 15 for A, B, room left and room right. One for the limiter |
| Display | 1 | 128 x 64 dots, for the effect, its time and the tempo |

## The cable

As [the button board's](SPEC.md#the-cable), with three differences: the board says `Knob board`, its number is `1209:0002`, and 20 bytes go back.

## From the board to the mixer: 64 bytes

The low byte comes first. The first 16 bytes are those of the button board, except the first one.

| Byte | Size | What |
|---|---|---|
| 0 | 1 | `0x81`: the mixer's board, version 1. The button board says 1 here, so neither is taken for the other |
| 1 | 1 | Bits 0, 2 and 3 as on the button board: simulated, started again after a hang, and nothing heard from the mixer for half a second. Bit 1: all three converters answer, so the places mean something |
| 2 | 2 | Start number |
| 4 | 2 | Message number |
| 6 | 2 | The last request number, or 0 |
| 8 | 4 | The board's clock in µs |
| 12 | 4 | Changes of the buttons since the start |
| 16 | 2 | What is down now, one bit for each button |
| 18 | 2 | Clicks of `TIME`, clockwise adds |
| 20 | 16 x 12 bits | The places of the knobs and sliders: 0 is the left end or the bottom, 4,095 the other one |
| 44 | 1 | Movements that were no press, and steps of `TIME` that can't be |
| 45 | 1 | The two turning switches, 4 bits each: the effect (1 echo, 2 reverb), then the channel (1 A, 2 B, 3 both). 0: not known |
| 46 | 6 x 3 | The last six changes, the newest first |

One change: bits 0 to 3 are the number of the button, bit 4 is 1 for down, and the upper 19 bits say how long before the message's time it began, in steps of 32 µs. `0x7fffe` there means longer ago than 16.7 seconds. Three bytes of `0xff` mean that there is no such change yet.

**Six changes and not eight,** because 16 places need the room. Six are three whole taps that nobody saw. After 100 ms without a message the board counts as gone anyway.

| Number | 0 | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|---|
| Button | Cue A | Cue B | `ON/OFF` | `TAP` | `BEAT ◀` | `BEAT ▶` | free: `TIME` can't be pushed |

| Number | 0 to 5 | 6 to 11 | 12 | 13 | 14 | 15 |
|---|---|---|---|---|---|---|
| Place | Gain, High, Mid, Low, Filter, Slider of A | the same of B | Main | Blend | Headphones | `LEVEL/DEPTH` |

## From the mixer to the board: 20 bytes

| Byte | Size | What |
|---|---|---|
| 0 | 1 | `0x81` |
| 1 | 1 | 0 |
| 2 | 2 | Request number: the board sends it back at once |
| 4 | 2 | Which lights of the buttons are on |
| 6 | 2 | Which blink. This counts more |
| 8 | 4 x 1 | How loud: A and B before their sliders, room left, room right. Half decibels above -60 dB, and 0 is dark. 120 is 0 dB, one track at full volume |
| 12 | 1 | How much the limiter of the room takes away, in half decibels |
| 13 | 1 | Which effect and which channel, as in byte 45 |
| 14 | 1 | The echo time in the list of beats, counted from 1. 0: beside the beats |
| 15 | 1 | 0 |
| 16 | 2 | The tempo in tenths of a beat per minute |
| 18 | 2 | The time of the effect in ms |

The mixer sends this every 10 ms. The board only shows it, and never decides anything.

## Reading the messages

`Reader` in [`message/src/mixer/`](message/src/mixer/reader.rs) does this. The rules [R1 to R9 and R12](SPEC.md#reading-the-messages) hold here word for word, and they are the same code for both boards. The mixer stands where the player stands there. Only two things differ:

- In R3 and R4 the limit is six changes, not eight.
- A press has a time that is up to 32 µs too late, because the ages go in steps of 32.

| Changes since the last message | What the mixer does (R4) |
|---|---|
| 0 | Nothing |
| 1 to 6 | Each one, once, the oldest first |
| 7 or more | It shows an error and presses nothing. A button that is up now is let go. One that is down now does nothing until it came up |

R10 and R11 are about the tempo slider, and this board has none. It has rules of its own:

- **K1.** When the board is there, first or again, the mixer is told at once where all 16 knobs and sliders and both switches stand, from the newest message. What it does with a knob that was moved in the meantime is [its own rule](../mixer/SPEC.md#exact-rules-how-fast-a-control-moves).
- **K2.** After that, a knob is told when it stands somewhere else than was told last, and never twice. The board leaves out what only trembles, so the smallest step counts. In one message, the buttons come first, then `TIME`, the switches and the knobs. A lost message loses no place: the next one holds it.
- **K3.** When a converter doesn't answer, the places in the message mean nothing. It shows once, no place is told, and the buttons go on. When all answer again, all 16 are told, also those that stand where they stood: the mixer may have stopped a control on its way there.
- **K4.** `TIME` is told as clicks since the last message, also over a gap. What was turned while the board was gone is not done.
- **K5.** A switch that stands between two places is not known for a moment. Then nothing is told, and the old place holds. Each switch is on its own.

**After the mixer stood still**, for example because its program was frozen, up to 63 old messages come first. They say where a slider was, not where it is. `true_at` gives the time at which the last message was made, on the mixer's clock. Only when that is later than the moment at which the mixer woke up may it believe the knobs, and let anything be heard (rule 117 of [the mixer](../mixer/SPEC.md)).

`cargo run -p board-tapes --bin replay` reads a tape of either board: the first byte of its messages says which one it is.

## What the board does with a knob

The code is [`mixer-watch/`](mixer-watch/src/board.rs). It looks at everything every 0.1 ms, as the button board does. In each look every converter measures two of its eight ways, so each knob is measured every 0.4 ms.

1. **Only a whole round counts.** Way 7 of each converter must say the middle and way 6 must say 0. Way 6 feels the ground of the controls with a wire of its own. When the ground wire of a slider breaks, its wiper goes to the top, but way 6 rises first, and nothing opens. Both may be 100 codes off. When a converter says something else there, or nothing, all that it said in this round is left out. After 5 bad rounds in a row (2 ms) the board says that it can't read its knobs, and after 50 good ones (20 ms) that it can again.
2. **The middle one of three measurements** goes on. So a single wrong one never counts.
3. **An average that follows the movement.** At rest a measurement counts for one part in 64. When the last few lie more than 4 codes beside the average, they count more, and 8 codes further they count whole.
4. **The ends are cut off:** 61 of 4,096 codes, 1.5%, at each end. A real knob stops up to 1% before the end of its track ([Bourns PTV09](https://www.bourns.com/docs/Product-Datasheets/PTV09.pdf) and [PTA](https://www.bourns.com/docs/Product-Datasheets/PTA.pdf), first page), and the converter can be 8 codes off. The rest is stretched to 0 to 4,095, and both ends are told exactly.
5. **What is told changes** when the average lies 1.5 steps beside it. 100 ms after the last change it goes to the nearest step once more, so that it doesn't stand at the edge of its band.

Compared in [the test](mixer-watch/tests/places.rs), all with the same dead band, with noise of 1 code. The data sheet of the converter gives 0.5:

| | Changes in 10 minutes at rest | Behind a slider that goes from end to end in 50 ms | Largest step when it goes slowly |
|---|---|---|---|
| Average of 4 | 51,191 | 0.7 ms | 3 |
| Average of 16 | 594 | 3.2 ms | 2 |
| Average of 64 | 0 | 13.1 ms | 2 |
| Middle one of 3, average of 4 | 38,159 | 1.1 ms | 2 |
| Middle one of 3, average of 32 | 0 | 6.9 ms | 2 |
| **Middle one of 3, average that follows the movement** | **0** | **0.5 ms** | **2** |

A turning switch stands somewhere when its voltage held for 20 ms. Between two places it says the old one, and after one second 0. Buttons and `TIME` go through [the same code](watch/src/contact.rs) as on the button board.

It speaks at each change of a button, a switch or `TIME`, at each new request, every millisecond while a knob moves, and at least every 10 ms. After the start it only looks for 30 ms, so its first message already knows everything.

**The lights.** One light of a column is on when it is at least as loud as the light says. A and B go from -30 to +12 dB and the room from -33 to +9 dB, 3 dB apart, as on the DJM-A9 ([manual](https://www.bhphotovideo.com/lit_files/963732.pdf), p. 24). Without orders for 500 ms the lights of the three buttons blink, twice a second, and all others are dark.

**The display** (128 x 64 dots, SSD1309) shows the effect and the tempo, the beats of the echo with the chosen one between its neighbours, the channel and the time in ms. When the mixer is silent, it says `NO MIXER`. One that stays for 10 minutes gets dim, because it would burn in.

It can't answer, so the board never knows whether it is there. Three things keep the picture right anyway:

- A byte goes out in 6 µs between everything else, at 1.4 MHz. A look may come in the middle of it, and then the wires to the display stand still until the converters are done. The display could follow 10 MHz ([SSD1309](https://www.hpinfotech.ro/SSD1309.pdf), p. 56). Slower is safer over 20 cm of cable.
- After each message its select wire goes up, and it should begin to count bits from the first one again. So a spark on the clock can spoil one strip of the picture, but not what comes behind it. Its data sheet doesn't say this in words. To be tried with a real one: a clock too many must be gone within a second.
- Every second it gets its settings, its brightness and the whole picture again. So a display that lost its power for a moment is right again within a second. The word that switches it off is only sent once, at the start, and it gets no new reset, because it would go dark each time.

## Pins

PROVISIONAL, nothing is wired. The table is [`mixer-watch/src/pins.rs`](mixer-watch/src/pins.rs).

| What | Pins | How |
|---|---|---|
| Six buttons, `TIME` A and B | GP2 to GP7, GP14, GP15 | To ground, 4.7 kΩ to 3.3 V |
| Three converters | GP16 to GP18 their answers, GP19 select, GP20 clock, GP21 question | One question goes to all three, at 1 MHz at most |
| Eight light chips in a chain | GP10 clock, GP11 data, GP12 latch, GP13 off | 5 MHz. 10 kΩ from GP13 to 3.3 V keeps them dark until the program runs |
| Display | GP0 data, GP1 clock, GP9 word or dots, GP8 select, GP27 reset | 1.4 MHz. 330 Ω in series in all five |
| For measuring | GP22 changes with each press and each release that counts, GP26 is high while the board looks | |
| Free | GP28 | To ground. Kept for a crossfader, nothing reads it yet |

| Way of the converter | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| Converter 1 | Gain A | High A | Mid A | Low A | Filter A | Slider A | ground, at slider A | middle |
| Converter 2 | Gain B | High B | Mid B | Low B | Filter B | Slider B | ground, at slider B | middle |
| Converter 3 | Main | Blend | Headphones | `LEVEL/DEPTH` | effect | channel | ground, at the headphones volume | middle |

A turning switch is one wire: 1 kΩ from ground to its first place, 2 kΩ from each place to the next, 1 kΩ from the last one to 3.3 V, and 47 kΩ from the wire to ground. With resistors of 1% at their worst, two places of the effect lie at least 590 codes apart (calculated).

Lights 0 to 14 are column A from the bottom, 15 is Cue A. 16 to 30 are B and 31 is Cue B. 32 to 46 are the left side of the room and 47 is `ON/OFF`. 48 to 62 are the right side and 63 is the limiter. The number is 8 times the place of the chip in the chain, plus its output.

## Parts

| Part | Why this one |
|---|---|
| Raspberry Pi Pico 2 H | As on the button board |
| 3 x [MCP3208](https://ww1.microchip.com/downloads/en/DeviceDoc/21298e.pdf) | A converter with 8 ways, 11.3 to 11.7 real bits (p. 2 and 10), and legs that a hand can solder. The Pico's own has 9.2 ([p. 964](https://datasheets.raspberrypi.com/rp2350/rp2350-datasheet.pdf)) and no promise for its bends |
| 100 nF from each wiper to ground, at the converter | Holds the voltage while the converter takes its sample, and while a worn contact lifts. Not 10 nF: then a slider would move its neighbour by 8 codes (calculated) |
| 220 kΩ from each wiper to ground, at the converter, and from each way 6 | When the wire of a wiper breaks, only its capacitor is left. Each measurement brings a bit of the way before along (20 pF, p. 3 and 21), and a closed slider would open by itself: beside a knob at its top, 93% of its way in 5 s. With the resistor it falls to 0 in a tenth of a second and stays there (calculated and tested). 330 kΩ could stay open by 1%. It has a price: it moves the middle of a 10 kΩ knob down by 23 of 4,096 codes, 0.6%, and a knob with a bad contact dips by 4.4% when that lifts for 1 ms. The mixer takes 82 codes on each side as the middle, and a middle that was measured has the 23 in it |
| 8 x [TLC5916](https://www.ti.com/lit/ds/symlink/tlc5916.pdf), each with 5.6 kΩ | The same current for each light, 3.3 mA, without a resistor for each one and without flicker |
| Display with an [SSD1309](https://www.hpinfotech.ro/SSD1309.pdf), 128 x 64 dots | It runs from 3.3 V, leg 36 of the Pico, and five wires tell it what to show. On the module (Waveshare 2.42 inch, [drawing](https://files.waveshare.com/wiki/2.42inch-OLED-Module/2.42inch-OLED-Module-Schematic.pdf)) they go through a level shifter, the [TXB0108](https://www.ti.com/lit/ds/symlink/txb0108.pdf). With 5 V it would ask for 3.25 V as a high (p. 5), and the Pico gives 3.3 at best. No resistor to 3.3 V or ground may be stronger than 50 kΩ (p. 17), and it takes no slow edges (p. 5), so the reset has a pin of its own and not a resistor with a capacitor |
| [MCP1700-3302E](https://ww1.microchip.com/downloads/en/DeviceDoc/MCP1700-Low-Quiescent-Current-LDO-20001826E.pdf) | A supply of their own for the knobs and converters. The lights have a ground wire of their own |

Everything together takes at most 400 mA of the 500 that USB gives, 80 of them for the display (calculated).

## Tests

- **[`mixer-watch/tests`](mixer-watch/tests):** pretended hands, wires with noise, and the board without its chip.
  - Nobody touches the panel for a pretended hour, with noise of 1 code at all voltages: 360,000 messages, all the same. It stays calm up to noise of 2 codes, and with 3 codes of hum.
  - A slider goes from end to end in 50 ms: each message is at most 0.96 ms behind the hand. In the mixer it is at most 2.91 ms, with the wait for the cable and for the next message. When it takes 500 ms, 1.71 and 3.67 ms, which are 14 and 30 steps of 4,095.
  - A contact that lifts for 1 ms (the knob dips by 0.3 dB for less than 4 ms), each of the 16 wiper wires broken at five places beside a knob at its top, the ground of a slider broken, single wrong measurements, converters without answer, supply or reference, turning switches that touch nothing on their way.
- **[`emulator/run-mixer.ts`](emulator/run-mixer.ts):** the real file for the chip runs in an emulated Pico 2, with pretended converters, light chips and a pretended display at its pins. It turns knobs, presses, turns `TIME`, pulls out the converters, reads the lights, loses seven changes, takes the power of the display away for a moment, and adds a bit on its clock. It also stops the looks, and later the main loop in the middle of a byte for the display. Each time the chip has to start again by itself. It fails when the converters are asked faster than their data sheet allows, or the display gets less than 0.25 µs for a step.
  - 23,454 looks: half of them take less than 53 µs, the longest 88.8 µs of the 100 that there are. The emulator counts the time that the flash takes. When the program ran from there, the longest took 128 µs, and one clock of the converters only 0.63. So now all of it runs from the memory.
  - One clock of the converters takes at least 1.11 µs, so they are asked at 0.90 MHz. Their data sheet allows 1 MHz at 2.7 V and more at a higher supply.
  - The display shows a change after 39.2 ms, and that the mixer is silent after 38.7 ms more than the half second. Its picture is right after the main loop hung in the middle of a byte, and again half a second after its power was gone. The bit too many only hurts its own strip.
  - The pretended display clears its half byte only through the select wire, and not in a reset. The data sheet promises it for the reset (p. 23) and doesn't mention the select wire, so only a real display can show that.
  - [`mixer-watch/tests/emulated.rs`](mixer-watch/tests/emulated.rs) reads the tape of that run and compares every event and the picture on the display with what the hands did.

Not tested: a real knob, converter or cable.
