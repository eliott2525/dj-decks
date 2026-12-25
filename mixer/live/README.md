# Two live players into the mixer

**This is the part between two real players and the mix. When one player goes away, the other one plays on as if nothing had happened.**

It was tested with pretend players and a pretend sound card, on Linux. No real card, cable or player was ever connected, and nothing was played. The exact rules are 100 to 116 in [the mixer's plan](../SPEC.md#live-sounds).

## Try it

In `mixer/`:

```sh
cargo run --release -p mixer-live              # each player has a clock of its own
cargo run --release -p mixer-live -- --card    # both are plugged into the mixer's sound card
```

It prints one line for each second: whether the card runs, what each player does, the level of the four inputs, and how loud the room and the headphones are. Player A comes late, goes, and comes back. Then the sound card goes and comes back. At the end it compares the numbers with an evening in which A never came. If something is wrong, a line says `NO` and the program ends with an error. It takes some seconds and opens no sound card.

The tests: `cargo test -p mixer-live`.

## What was measured

On GitHub's Linux. Everything runs in calculated time, so each run gives the same numbers.

| Question | Measured |
|---|---|
| Does B change when A comes late, goes, or has a loose plug? | Not one bit in the headphones that play B, in 16 planned cases and 60 random ones. In the room both share one limiter: when it isn't working, not a bit of A is left half a second after its end |
| Is it silent with both sliders closed and no Cue? | Yes, exactly 0 on all four outputs. Also while players and the card come and go, and when a slider was closed while the card was away |
| Does the reserve last when the clocks differ? | Yes, for a minute with differences of up to 300 millionths. It is at most 44 frames away from where it should be, and never so low that the sound begins to fade |
| How exact is the sound after the correction? | The error is -103 dB or less up to 10 kHz, and -97 dB at 18 kHz |
| What does a player's end sound like? A note of 50 or 100 Hz, and what appears above 3 kHz | With a connection of its own: -75 dB. That is a little more than the -80 dB that we allow for a hand on a knob. A cable pulled out of the card: -8 to -11 dB, so a clear click |
| And its return? | -125 dB, so nothing |
| A connection that stands still for 20 ms | One gap of 26 ms, and then the same delay as before |
| The card stands still for 3 to 160 ms and says nothing | Up to 8 ms: nothing is heard of it later. Longer: one gap |
| Memory | 3.5 MB in all, and nothing is reserved while it plays |

## How long a sound waits

From the player to the moment for which the card gets the sound, at 48,000 frames per second:

| Piece of the player | Block of the card | Both on the mixer's card | A clock of its own |
|---|---|---|---|
| 64 | 64 | 136 frames, 2.8 ms | 368 frames, 7.7 ms |
| 128 | 128 | 200 frames, 4.2 ms | 496 frames, 10.3 ms |
| 256 | 128 | 200 frames, 4.2 ms | 624 frames, 13.0 ms |
| 256 | 256 | 328 frames, 6.8 ms | 752 frames, 15.7 ms |

These are exact for this program: a single number goes in, and we count where it comes out. 72 frames of it are the limiter, which the mixer always had. **What a real card adds is not in it:** its converters, its USB, and the block that it is just playing. A real network can need more reserve than the 1 ms that is planned here.

## The two ways in

| | Cables into the mixer's card | A connection of its own |
|---|---|---|
| In the program | `Source::Card { first }` | `Source::Own`, made with `input()` |
| Clocks | One, the card's. Nothing to correct | Each player has its own. The mixer reads it a little faster or slower |
| A player goes away | Its inputs are silent. A pause looks the same | The mixer knows it after 100 ms, and has faded it out before |
| The end of its sound | A hard cut. Nobody announces it | A fade of 2 ms |

One player can come in one way and one in the other.

## What is missing, and what it looks like

| What goes | What the program says | What still plays |
|---|---|---|
| A player with a connection of its own | "Player A sends nothing any more. Player B isn't touched by it." | The other player |
| Both players, each with a connection of its own | "Neither player sends anything any more. The mixer and its sound card still run." | Nothing |
| A player on the mixer's card | After 5 s: "Nothing comes in on inputs 1 and 2 (player A)." It names the possible reasons | The other player |
| One plug of a pair | After 5 s: "Nothing comes in on input 2, and input 1 has sound (player A)." | The other player, and one side of this one |
| The inputs of a card that still runs | "The sound card runs, but it brings too little sound in, or none." | Players with a connection of their own |
| The whole sound card | "The sound card of the mixer is gone. Neither player can be heard until it is back." It shows no levels, and counts the times | Nothing. Everything goes through this card |
| Inputs 3 and 4 don't exist on this card | "This sound card has no inputs 3 and 4. Player B can't be heard." | Player A |
| Outputs 3 and 4 don't exist | "This sound card has no outputs 3 and 4. The room plays, and there are no headphones." | The room |

## What the program can't know

It sees numbers. It doesn't see sockets, knobs or switches. These are the ones of the card in [team 17's study](#where-the-plan-comes-from), a Behringer UMC404HD:

| On the card | When it is wrong | What the program sees |
|---|---|---|
| `MIX` not on `PB` | The inputs go straight to the `MAIN OUT` sockets, past the mixer. There the next track can be heard with its slider closed. The plan uses other sockets for the room, and nobody has tried whether those stay clean | Nothing. Its own outputs are exactly 0 |
| `MONITOR` on A | The headphones play the room, not the track with Cue | Nothing |
| `MONO` pressed | Left and right are mixed, or the inputs reach both ears | Nothing |
| `PAD` pressed on one input | One side of a player is too quiet | A lower level. A quiet recording looks the same |
| `GAIN` too high | The top of the wave is cut off | Numbers at full volume. It counts them, and can't repair them |
| `GAIN` too low, or left and right not equal | Too quiet, or to one side | Levels that differ. Only with a test tone does that mean something |
| `INST` in place of `LINE` | Distorted | Nothing certain |
| `+48 V` on | A voltage on the sockets, meant for microphones | Nothing |
| The volume of the headphones or of the speakers | Too loud or silent | Nothing |
| Cable A in the sockets of B | The wrong slider moves the wrong player | Levels on the wrong inputs. It doesn't know which player is which |
| White and red changed over | Left and right are changed over | Nothing |
| A plug that is out, a player that is off, or a pause | Silence | Silence. All three are the same. An open cable can also hum. Above -60 dB the program takes that for sound, and says nothing |

Many of these can be found when the card measures itself through two cables: [`card-check`](../card/README.md) leads through that, step by step, and names what only an eye can see. It was never tried on a real card. **It is no listening test, so don't connect headphones or speakers with this page.** The study had an order for listening and withdrew it, because the headphones could become very loud.

## Not tried yet: real cards and connections

1. **Behringer UMC404HD on a Raspberry Pi 5.** Four in and four out at once, blocks of 128, for 2 hours without a gap. Linux must open the card itself (`hw:`), with the same size and the same number of blocks for in and out.
2. **The real delay,** from a press on a player to the speaker and to the headphones.
3. **Pulling cables:** a player's cable 20 times, with its slider up. How loud the click is, whether an open cable hums, and whether the card itself ever disappears from Linux.
4. **Pulling the USB cable of the card,** and putting it back. How long Linux needs to say it, and whether the card comes back under the same name with four ways in and out.
5. **The supply of the card alone.** Nobody knows whether it goes on from the USB cable.
6. **`MIX` turned while a player plays,** with both sliders closed. The room must stay silent.
7. **The boards from HiFiBerry** (DAC8x and ADC8x). Linux opens them with eight in and eight out, and we would use the first four.
8. **A network between two boxes,** with real clocks: how late pieces really come, and how large the reserve has to be.
9. **Two players in boxes of their own,** with real cables. As [programs of their own on one computer](../../three/README.md), they work.
10. **A mixer that runs all night.** The longest pretend run lasts 1 minute.

## What a program around it has to do

- **Open the card,** and call `LiveMixer::fill` for each block, with the inputs and the outputs of the same moment. [`card-check`](../card/README.md) does that for its measurements. No program does it for playing yet.
- **Say `card_gone()`** when the driver says so. Keep looking for the same card, and never take another one, not even the HDMI socket. The outputs come from [`Outputs`](../core/src/outputs.rs).
- **Give each player `Blocks`** that are true. When its pieces are longer than it said, the reserve is too small, and each piece can end in a gap. `Inlet::longest` shows it. A block of the card that is longer, up to 4,096, costs one gap, and then the delay is longer.
- **Use one clock for `now`,** the same for the card and for every player.
- **Send the place of every control at the start.** The sliders and all volumes of a new mixer are at 0, whatever the real knobs say.

- **Decide what happens when the card is back.** As it is here, the room plays again by itself after 40 ms, as loud as before. That is good at a party, and bad for somebody who holds the headphones or a cable just then. So before anybody touches the card's cables, the speakers and the headphones go down.

Two things to know. When the card comes back, an echo that was ringing goes on ringing. And a player that isn't at the mixer's rate is refused, because nothing here changes one rate into another.

## Where the plan comes from

The numbers of the inputs and outputs, the wiring and the switches come from a study for [chapter 10](../../ROADMAP.md), `hardware/mixer/`, which isn't in this version yet. It is a proposal: nothing in it is bought or decided.
