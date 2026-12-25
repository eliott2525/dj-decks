# The board behind the mixer's knobs

**A small board of its own reads the knobs, the sliders and the buttons of the mixer, and tells the mixer over one USB cable. It works as [the button board](SPEC.md) of the player does.**

This is the contract between the board and the mixer for chapters 9 and 10 of the [roadmap](../ROADMAP.md). It is written ahead of them, as a proposal: no part is bought, and nothing here has touched a real knob. The bytes are in [`message/src/mixer/`](message/src/mixer/message.rs).

## What is on the panel

| Kind | How many | Which |
|---|---|---|
| Knob with a click in the middle | 10 | Gain, High, Mid, Low and Filter, for A and for B |
| Knob with two ends | 4 | Main volume, Blend, Headphones volume, `LEVEL/DEPTH` |
| Slider | 2 | A and B |
| Knob without ends, with clicks | 1 | `TIME` of the effect |
| Button | 6 | Cue A, Cue B, `ON/OFF`, `TAP`, `BEAT ◀`, `BEAT ▶` |
| Turning switch | 2 | Which effect, which channel |
| Lights | | One in Cue A, Cue B and `ON/OFF`. Columns for A, B and the room. One for the limiter |

## The cable

As [the button board's](SPEC.md#the-cable), with three differences: the board says `Knob board`, its number is `1209:0002`, and 20 bytes go back.

## From the board to the mixer: 64 bytes

The low byte comes first. The first 16 bytes are those of the button board, except the first one.

| Byte | Size | What |
|---|---|---|
| 0 | 1 | `0x81`: the mixer's board, version 1. The button board says 1 here, so neither is taken for the other |
| 1 | 1 | Bits 0, 2 and 3 as on the button board. Bit 1: the converter answers, so the places mean something |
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
| Button | Cue A | Cue B | `ON/OFF` | `TAP` | `BEAT ◀` | `BEAT ▶` | `TIME`, pushed |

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
| 8 | 4 x 1 | How loud: A, B, room left, room right. Half decibels above -60 dB, and 0 is dark. 120 is 0 dB |
| 12 | 1 | How much the limiter of the room takes away, in half decibels |
| 13 | 1 | Which effect and which channel, as in byte 45 |
| 14 | 1 | The echo time in the list of beats, counted from 1. 0: beside the beats |
| 15 | 1 | 0 |
| 16 | 2 | The tempo in tenths of a beat per minute |
| 18 | 2 | The time of the effect in ms |

The board only shows this. It never decides anything.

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

- **K1.** When the board is there, first or again, the mixer is told at once where all 16 knobs and sliders and both switches stand, from the newest message. What the mixer does with a knob that was moved in the meantime is not decided here.
- **K2.** After that, a knob is told when it stands somewhere else than was told last, and never twice. The board leaves out what only trembles, so the smallest step counts. In one message, the buttons come first, then `TIME`, the switches and the knobs. A lost message loses no place: the next one holds it.
- **K3.** When the converter doesn't answer, the places in the message mean nothing. It shows once, no place is told, and the buttons go on. When it answers again, the knobs that stand somewhere else are told. When the board came without its converter, all 16 are told then.
- **K4.** `TIME` is told as clicks since the last message, also over a gap. What was turned while the board was gone is not done.
- **K5.** A switch that stands between two places is not known for a moment. Then nothing is told, and the old place holds. Each switch is on its own.

**After the mixer stood still**, for example because its program was frozen, up to 63 old messages come first. They say where a slider was, not where it is. `true_at` gives the time at which the last message was made, on the mixer's clock. Only when that is later than the moment at which the mixer woke up may it believe the knobs, and let anything be heard (rule 117 of [the mixer](../mixer/SPEC.md)).

`cargo run -p board-tapes --bin replay` reads a tape of either board: the first byte of its messages says which one it is.
