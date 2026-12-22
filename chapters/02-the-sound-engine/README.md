# The sound engine

**In memory, a track is a long list of numbers. The sound engine reads that list and hands the numbers to the sound card. Play, Cue, loops, tempo and scratching all do the same thing: they choose which number is read next.** Key lock is the one exception.

![The same list of numbers, read in four ways](reading.svg)

## What you just did

| You used | The engine |
|---|---|
| Play | Reads the next number, then the next one |
| Cue | Jumps to a position you marked, and stops there. When the track is stopped, Cue moves the mark |
| Loop | Reads up to the end of the loop, then jumps back to its start |
| Quantize | Moves the marks of the loop onto the nearest beat, so the jump lands in time |
| Tempo | Takes bigger or smaller steps |
| Wheel, to scratch | Takes the steps your hand makes, forwards or backwards |

One position and one step size: that is most of a player. [Inside the engine](../../engine/tour/README.md) goes through the engine we built, from the whole down to single numbers.

## What the numbers are

Each number says how far the speaker should be pushed or pulled at one instant. A CD-quality track has 44,100 of them per second for the left speaker, and as many for the right. That makes about 32 million numbers for a 6-minute track, or 127 MB in memory if each one takes 4 bytes.

The numbers are close enough together to draw a smooth curve. When a step lands between two numbers, the engine works out the value on the curve.

## Why key lock is different

Bigger steps make the track faster and its notes higher. Both come from the same step, so changing the step can't separate them. At +4%, every note goes up by about two thirds of a semitone, the distance between two neighbouring piano keys.

Key lock separates them:

1. It cuts the track into short slices. In the drawing they last 20 ms.
2. It reads each slice with normal steps, so the notes stay where they were.
3. Between two slices it skips a little ahead, or goes back a little, to follow the tempo.
4. It fades each slice into the next, at a place where the two curves look alike.

This takes far more calculation than a step, and the joins can blur or move a kick. We measured the simple version in the drawing: some kicks land up to about 16 ms off. It also makes no sense while you scratch, because your hand is supposed to change the pitch. Mixxx, an open source DJ program, [switches key lock off while you scratch](https://github.com/mixxxdj/mixxx/blob/1a41440/src/engine/enginebuffer.cpp#L960-L973), and so does the drawing.

## Why a loop must not click

At the end of a loop, the last number and the first number of the loop have nothing to do with each other. If the engine cuts from one to the other, the speaker is asked to jump, and you hear a click.

So for 10 ms the engine reads both places and fades from one to the other. Mixxx [blends its loops too](https://github.com/mixxxdj/mixxx/blob/1a41440/src/engine/readaheadmanager.cpp#L211).

Pressing Loop out late needs one more thing. With Quantize on, the end of the loop goes to the nearest beat, which may already be behind you. The engine then goes back by exactly one loop length. If you press 60 ms after the beat, you land 60 ms after the start, so the beat goes on.

With Quantize off, the join is still smooth, but the loop is as long as you made it. If it isn't a whole number of beats, the rhythm stumbles at each repeat.

## What a glitch is

The sound card never waits. It asks for a small block of numbers, for example 256, and needs the next block 5.8 ms later. If the engine is late even once, there is nothing to play, and you hear a click or a hole.

So the part that reads the list does nothing else. Opening files, decoding and drawing the screen happen elsewhere, as [we already decided](../../DECISIONS.md#decided).

## The decision: whose engine?

There are three ways to get one. All three can scratch, loop and lock the key.

| | Write our own | Change OpenDeck | Change Mixxx |
|---|---|---|---|
| What it is | A small program in Rust, a language made for fast and reliable programs | [An open source player](https://github.com/audiodestrukt/freedj-3000) that copies the screen and buttons of a CDJ-3000, also in Rust | [A complete DJ program](https://github.com/mixxxdj/mixxx) for a computer, in C++ |
| Size of the code | Only what our list needs | About 80,000 lines | About 305,000 lines, 29,000 of them for the engine |
| Proof on a Raspberry Pi | None yet | Its author measured about 0.6 of one core out of four on a Pi 5 | [TriMixxx](https://github.com/usr-ein/TriMixxx) runs a modified Mixxx on a Pi 4 |
| First sound | Takes longest | Soon | Soon |
| You learn how it works | Yes, we write each part | By reading someone else's code | By reading someone else's code |
| The hard part | Clean key lock, natural scratching and no glitch | Replacing its CDJ screens and habits with ours | Cutting a four-deck program down to one player |
| Licence | Ours stays MIT | If we share it, it must be GPL: whoever gets the program can also get its code and reuse it under the same terms | GPL too |

**We chose to write our own**, and to study how Mixxx solves each problem without copying its code. The reading part is small, as you just saw. The two hard parts already exist as free libraries that work with our licence: [Symphonia](https://github.com/pdeljanov/Symphonia) decodes the files, and [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) does key lock. We can test it early, and every part will be one you understand.

The risk is the wheel: scratching that feels natural takes many tries. If our engine can't pass the test below, we start from OpenDeck, which already runs on the computer we chose.

## What we built

We build the engine in six steps. [The plan](../../engine/SPEC.md) says what each one adds.

### Step 0: a judge for the engine

Before the engine, we built the thing that judges it: the **bench**. It plays a deck without a sound card, on tracks we calculate ourselves, so the right answer is always known.

- **Clicks.** A click is a sudden step in the sound, and a step holds high sounds. So the bench plays only low notes, under 200 Hz, and listens above 3 kHz. Anything up there was made by the deck.
- **Beat.** It plays kicks and finds where each one lands, how loud it is, and whether its shape changed.
- **Position.** Each number of a special track says its own place. So the bench knows which number came out, and compares it with the position that the deck shows.
- **Speed.** It times every block, and keeps the slowest.

How do we know that the judge is right? We gave it decks that are wrong on purpose. Each one must fail its own test and pass the others:

| Deck | What the bench finds |
|---|---|
| The right one | Nothing. -131 dB above 3 kHz, kicks at 0.00 ms |
| Cuts instead of blending | A click at -8 dB. The limit is -80 |
| Half a millisecond late after a jump | Kicks 0.50 ms late. The limit is 0.1 |
| 3 hundredths of a semitone too high | Exactly that |
| One slow moment | A block that takes 30% of its time. The limit is 10% |
| Left and right swapped, one side silent, a quiet hum, a wrong position | Each one is seen |

The last row was missing in the first version. Two AI models from different companies had the job of fooling the bench, and they did: it said "ok" to a deck with no sound on the right.

In the second round they found a better one: a deck that goes silent for 10 ms at each jump, so softly that there is no click. Every measure looked just before or just after the hole. So now the bench also holds one long note through a jump. A right jump changes nothing in that note, and a hole can't hide.

In the third round both found the same deck: it made the first jump right, and forgot all the others. The bench had only checked the first one. Now it repeats a loop of 60 ms a hundred times and checks every number outside the blends. The right deck has none wrong after 100 laps.

What the bench still can't do: judge a loop shorter than 80 ms by its kicks. In step 2 we compare such a loop with one we calculate.

## This chapter is finished when

You play for 30 minutes from the keyboard with no glitch. The engine counts every late block, and the count must be zero.
