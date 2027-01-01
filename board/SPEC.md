# The button board

**A small board of its own reads the buttons, the tempo slider, the Browse knob and the wheel. It notes when each press was made, and tells the player over one USB cable. No press gets lost without anyone noticing.**

This is the contract between the board and the player for chapters 6 and 7 of the [roadmap](../ROADMAP.md). It is written ahead of them, as a proposal: no part is bought, and nothing here has touched a real button. The code is the exact form: [`message/`](message/src/lib.rs) for the bytes and the rules of reading, [`watch/`](watch/src/lib.rs) for what the board does with its contacts.

## The parts

| Folder | Is | May not |
|---|---|---|
| `message/` | The bytes, and `Reader`, which turns them into news: which button, when, what went wrong. For the board and for the player | Know USB, Linux, threads or a clock |
| `watch/` | What a press is, the pin table, when to send. The whole board, without its chip | Know the chip |
| `firmware/` | The program for the Raspberry Pi Pico 2: joins the chip to `watch/` | Decide anything about a press |
| `tapes/` | Pretended hands, a pretended cable, and the tools below | Pass for a real board |
| `recordings/` | What the board says in each pretended scene, and the news that the player must get | Be changed by hand |

The player's side of the cable is not here: opening the board in Linux, and telling the deck. That program gives the bytes to `Reader`, and does what the news say.

## The cable

USB at full speed, as a HID device with our own kind of message: 64 bytes to the player, 8 bytes back, both without a report number. The player may ask every millisecond, and Linux shows the messages through `hidraw`. The board says `Button board`, and until we have a number of our own it uses `1209:0001`, which is only for tests at home.

- The board sends at each change, and at least every 10 ms. While the wheel turns, the slider moves or a hand is on the wheel: every millisecond.
- Linux keeps 63 messages for a program that is slow, and then drops the **newest** without a word. The rules below survive that.
- A write to `hidraw` begins with one more byte in front, 0, because our orders have no number. A read has no such byte.

## From the board to the player: 64 bytes

The low byte comes first. All totals go round at their end, and only differences count.

| Byte | Size | What |
|---|---|---|
| 0 | 1 | Version: 1. It changes when a byte changes its meaning |
| 1 | 1 | Bit 0: **simulated**, the hands were pretended. Bit 1: a wheel answers. Bit 2: the board started because its program hung. Bit 3: the board has heard nothing from the player for half a second |
| 2 | 2 | Start number: another one after each start |
| 4 | 2 | Message number |
| 6 | 2 | The last request number that came from the player, or 0 |
| 8 | 4 | The board's clock in µs. Everything in the message was true at this moment. Goes round after 71.6 minutes |
| 12 | 4 | Changes since the start: how many times a button went down or came up |
| 16 | 4 | What is down now, one bit for each button |
| 20 | 2 + 2 | The tempo slider, track 1 and track 2: 0 to 65,520 |
| 24 | 2 | Browse clicks, clockwise adds |
| 26 | 1 | Movements of a contact that were no press, outside the normal trembling: a worn button |
| 27 | 1 | Steps of the Browse knob that can't be |
| 28 | 4 | Steps of the wheel, 16,384 for one turn, clockwise adds. The average of the last 8 looks, so it is 0.35 ms older than the message's time |
| 32 | 8 x 4 | The last eight changes, the newest first |

One change: bits 0 to 4 are the number of the button, bit 7 is 1 for down, and the upper three bytes say how many µs before the message's time it began. `0xffffff` there means longer ago than 16.7 seconds. Four bytes of `0xff` mean that there is no such change yet.

| Number | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 31 |
|---|---|---|---|---|---|---|---|---|---|---|
| Button | Play | Cue | Loop in | Loop out / Exit | 4 beat | 8 beat | Browse push | Jump back | Jump ahead | A hand on the wheel |

See the [study controls](../prototypes/player-3d/README.md#controls) for the gap between the model and this pin table.

The hand is slower than the buttons: the chip in the firmware trial needs about 10 ms to be sure of it, by calculation. The board gives the time at which the chip said it.

The board only says that a button went down. What `4 beat` does while a loop is on is up to the player.

## From the player to the board: 8 bytes

| Byte | Size | What |
|---|---|---|
| 0 | 1 | Version: 1 |
| 1 | 1 | Bit 0: no power for the chip that feels the hand. It learns what "no hand" is when the power comes back, so the player can let it learn again |
| 2 | 2 | Request number: the board sends it back at once. One at a time, never 0 |
| 4 | 2 | Which lights are on, one bit for each button |
| 6 | 2 | Which lights blink. This counts more |

Send it when a light changes, and at least every 100 ms. The lights show what the deck does, never what the finger did. When the board hears nothing for 500 ms, all lights blink: the player's program has stopped.

## Reading the messages

`Reader` does all of this. The tests name these rules.

- **R1.** Each message holds the whole state. A lost message does no harm by itself.
- **R2.** The player compares the count of changes with the last message of the same start.
- **R3. Zero to eight new changes:** each one is done, once, the oldest first, with its own time. That is up to four whole taps that nobody saw.
- **R4. More than eight:** at least one is gone, and nobody knows which. The player shows an error. A button that it holds for down and that is up now is let go. No press from the gap is done, also not those that the list still shows: without the first one, they can mean something else. A button that went down in the gap does nothing until it came up. This also counts when everything is up before and after.
- **R5.** What is down when the player begins to listen does nothing until a finger let go of it. It is never a press.
- **R6. The board is gone** when Linux says that it is unplugged, when it says nothing for 100 ms, or when it starts again (another start number, or a clock that went back). It also counts as gone when the player itself stood still for so long that the board's clock can have gone round, which takes 71.6 minutes. At that moment everything that was held is let go: Cue, a loop key, the hand on the wheel. A track that was started with Play plays on. When the board comes back, R5 counts again. If it is the same board that went on meanwhile, with the same start number, and its count of changes is higher, the player shows an error, also for a single change. None of them is done: they are too old. After a cable that was out, nobody can count, because the board had no power.
- **R7. When the player begins to listen**, old messages can come first: one that waited in the board, and more that waited in Linux. So at first the player only finds out what is true. While it reads old messages, each has waited less than the one before, and the last is the newest there is. When two such last ones are 50 ms apart and waited the same, to 20 ms, the player says that the board is there. Until then R5 counts. A press in that time is not done, and shows.
- **R8.** A press that is more than 1 second old, or whose time nobody knows, is not done, and shows. How old it is counts before R12 moves its time. A release always counts.
- **R9.** The list must lead from what was down to what is down. When it doesn't, a program has a fault. It shows, nothing in the list is done, and the state counts, as in R4.
- **R10.** The tempo follows the slider from the start. After the board was gone, the tempo stays as it is until the slider has moved by 1 mm of its 100. It is measured from the first place where both tracks agree.
- **R11.** When the two tracks of the slider differ by more than 2%, the tempo stays, and it shows.
- **R12. Times.** For each message, the player takes its own time minus the board's. The smallest of the last 2 seconds waited least, so it says how the clocks lie. It never grows by more than a thousandth of the time that passed: two clocks don't drift apart faster. So a player that was busy still knows how old a message is. A press gets the board's time plus that. It is never later than now, and never earlier than the press before it.

**Whoever calls `Reader`:**

- Read from the moment that the board is open, and all the time. Nothing on this way may wait for the screen, the stick or a file.
- Give it all messages that are waiting before you say `quiet`. Otherwise a player that was busy for 100 ms takes its own slowness for a silent board, and lets go of Cue.
- The times are microseconds of one clock that never jumps, `CLOCK_MONOTONIC` on Linux, the same one that the deck uses.
- `Here` holds the flags of byte 1: if there is a wheel, and if the board had to start again because its program hung. A wheel that is lost later is an error of its own. So is a board that hears nothing from the player any more.

## What the board does with a contact

A metal contact closes, opens and closes again for a few milliseconds. The board looks every 0.1 ms.

- **B1.** A press is told when 3 looks agree, 0.2 ms after a clean contact. A release is told when it held for 3 ms, so a contact that opens for a moment doesn't press Cue twice. Both get the time of their first sign, at most 5 ms before. When another button goes down meanwhile, that one is told first, and the release comes right behind it.
- **B2.** After each change comes a pause: until nothing has moved for 10 ms, or 15 for the Browse push. In the pause, a press or a release must hold for 5 ms, or 10 for the Browse push. That is the longest that the makers of the two switches say they tremble. So trembling is never a second press, however long it goes on, as long as no single movement in it is longer than that. A real press right behind a release is seen when each lasts that long. The board also starts with a pause, because a finger can be moving at that moment.
- **B3.** Each contact has its own clock. No button ever waits for another.
- **B4.** Browse counts a click when contact A has closed and opened, and contact B changed in between. Both at once is counted as a step that can't be, and not guessed.
- **B5.** The tempo is the average of the last 64 measurements of each track: 6.4 ms.
- **B6.** The wheel's sensor is asked in each look, and the last 8 angles are averaged. They become a total that never jumps. When the sensor complains about an error, the board reads its list of errors, because it would go on complaining. Without a good answer for 5 ms there is no wheel, and the hand is let go.
- **B7.** The chip that feels the hand is fed by the board. It lets go of its line for 15 µs before each measurement, so one look without a hand doesn't count. A hand that lies on the wheel when the power comes on is learned as "no hand". Then the player can take the power away for a moment.
- **B8.** If the looks or the main loop of the program stand still for 100 ms, the board starts again by itself, and says so. A cable that is out, or a player that sleeps, doesn't do that.

3 ms, 5 ms, 10 ms and the 100 ms are first values. Our own switches decide.

## Pins

![The pins of the board](pins.svg)

The table in [`watch/src/pins.rs`](watch/src/pins.rs) is the only place where they are written down. The program, the tests and this drawing read it. **Provisional: check each line with the board in your hand, and unplug the cable before you move a wire. 3.3 V only.**

## Tapes

A tape is a text file: what arrived at the player's end, with the time in µs on the player's clock. Any language can read it.

```text
board-tape 1
title Cue is held, and the cable comes out
about ...
hands SIMULATED: pretended hands, no real board
0 opened
6000 message 0101...    64 bytes, as 128 letters
400000 closed
1600000 end
```

To replay one: `opened` and `closed` are what Linux reports. When nothing comes, call `quiet` every 20 ms after the last line. The file `.news` with the same name holds what `Reader` must say, one line for each news, first the time when it is told and at the end the time when it was made.

```sh
cargo run -p board-tapes --bin replay recordings/nine-unseen.tape   # what the player does, in words
cargo run -p board-tapes --bin make-tapes                           # writes all tapes again
cargo run -p board-tapes --bin draw-pins                            # draws pins.svg again
```

A tape can't test the round trip of a request, and it can't test Linux.

The tapes in `recordings/` come from pretended hands on the same rules as in the program (`watch/`). The tape of the emulated chip comes from the program itself. Neither knows what a real contact or a real cable does.

## Tests

| What | How we know |
|---|---|
| Each byte has its place | The bytes are written down a second time in the test |
| R1 to R12 | Messages made by hand: 0 to 10 new changes, both counters going round, three ways to lose the board, old messages in front, a player that reads seldom or stood still for 20 seconds, clocks that drift apart for three hours |
| No press is lost or invented | Hours of random pretended fingers that tremble, on nine buttons at once, compared with what the board told. With gaps of any length: changes that were done plus changes that the errors counted are exactly all changes |
| Nothing sticks when the player is slow | 600 random lives of 20 seconds, with a player that is busy for up to 6 seconds, also twice behind each other, a Linux that drops messages, and a cable that goes in and out |
| Cue comes back when the cable is out | The tape drives the real sound engine: the track stops at the cue point, and does not start again |
| The program fits the chip | It is built on GitHub for each change |
| The real program says the right messages | `board.uf2` runs in [an emulated Pico 2](https://github.com/c1570/rp2350js), a program that pretends to be the chip. It starts, is found on the USB side, and reports pretended presses, Browse, tempo, wheel, a light, nine unseen changes, and its own hang with a new start |
| **A real button, a real cable, a real board** | **Not yet. That is the test of chapter 6:** 1,000 presses by hand on each button, none missed, none extra, none stuck |

## Open

- A USB number of our own, before a board leaves the house.
- 2 ms instead of 1 for a press that comes late, in the engine's rule 2: after the first measurement with a real board and a loaded Raspberry Pi.
- The [wheel will be homemade](../DECISIONS.md#wheel-build). The firmware trial assumes an AS5048A for the angle and an AT42QT1011 for the hand. The sensors are still open. Neither has been tested on the wheel. Which way the AS5048A counts isn't in its datasheet: one line in the pin table turns it round.
- A sensor without power whose wire lies at 0 V looks like a wheel that stands still at 0.
- If a hang really starts the whole chip again. The program asks for it as Raspberry Pi's own code does, and only a real board can show it.
- Which end of the slider is faster.
