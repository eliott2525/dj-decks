# Where we are

**Now: chapter 2, The sound engine.** Updated 2026-12-22.

## Next step

The owner tries step 1 of [the engine plan](engine/SPEC.md) on the Mac: load a track, then Play, Pause and Cue. The command is in [pull request 6](https://github.com/eliott2525/dj-decks/pull/6). After that comes step 2, loops.

## Waiting for the owner

- Try step 1 with two or three tracks they know by heart, one with a loop they like. The tracks stay on their Mac.
- Play for 30 minutes. "late blocks" and "Mac overloads" in the window must both stay at 0.
- In the drawing of chapter 2: does the loop sound wrong at every lap, or only the first time it jumps back?

## Last things done

- Built step 1: the engine reads a track, plays, pauses and cues it, in a plain window for the Mac. Three rounds of attacks by two models from different companies. [What we built and measured](chapters/02-the-sound-engine/README.md#step-1-play-pause-and-cue).
- Read how Mixxx and OpenDeck do it: [the note](engine/notes/01-play-and-cue.md).
- Finished step 0 of the engine: the interface, the test bench and the test tracks.
- Wrote the plan for building the engine, and chose to write our own.
- Wrote the lesson of chapter 2, with an engine you can play.
- Decided to prepare tracks in our own Mac app. The player finds only the beat lines when a track was not prepared.
- Put key lock, scratching, filter and effects in version 1, and left sync and the crossfader for later.
- Tried a beat finder on ten songs and chose it as the first candidate for chapter 3.
- Chose loops with quantize for version 1, and left hot cues for later.

## What exists

The sound engine with Play, Pause and Cue, its test bench, and a test window for the Mac, all in `engine/`. No loops, tempo or wheel yet, and no parts bought. Buying starts in chapter 5.
