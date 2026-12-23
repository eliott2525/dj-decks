# Where we are

**Now: chapter 2, The sound engine.** Updated 2026-12-23.

## Next step

The owner tries steps 1 and 2 of [the engine plan](engine/SPEC.md) on the Mac: load a track, then Play, Pause, Cue and loops. The command is in [pull request 7](https://github.com/eliott2525/dj-decks/pull/7). Until then nothing is merged after step 0, and steps 3 (tempo and key lock), 4 (scratching) and 5 (loop sizes, beat jump, nudge and slip) are built on top.

## Waiting for the owner

- Try step 1 with two or three tracks they know by heart, one with a loop they like. The tracks stay on their Mac.
- Play for 30 minutes. "late blocks" and "Mac overloads" in the window must both stay at 0.
- Load a few tracks without saved beats: are the lines on the kicks at the start and at the end of the track? Is the strong line on the first beat of the bar?
- On a CDJ, with a loop on: pull the first kick back with the wheel. Do you hear what is before the loop, or its end?

## Last things done

- The test window finds the tempo, the beats and the first beat of the bar by itself. An AI model helps, and the rest works without it. [How well it works](engine/notes/06-beat-finder.md). Not tried on the Mac yet.
- Joined scratching (step 4) with the final loops, tempo and key lock. The owner scratched real music with this engine in a browser: really good. He hasn't tried it in the Mac window yet. The second attack on it is running.
- Took a repair out of our key lock that put held basses and chords out of tune. [What it changed](engine/notes/03-key-lock-measures.md#with-held-pads-and-without-the-kick-repair).
- Joined the final loops of step 2 (after three rounds of attacks) with tempo and key lock (step 3), and repaired the faults that a second breaker found in the deck around the grain machine. Not tried on the Mac yet.
- The owner chose the blend of a loop by ear, in two blind tests: [10 ms](engine/notes/02-loop-blend.md#what-the-owner-heard).
- Built step 2: loops, with a blend that ends on the beat. Three rounds of attacks by two models from different companies: the last one found nothing serious. [What we built and measured](chapters/02-the-sound-engine/README.md#step-2-loops).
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

The sound engine with Play, Pause, Cue, loops, tempo and key lock, its test bench, and a test window for the Mac, all in `engine/`. No wheel yet, and no parts bought. Buying starts in chapter 5.
