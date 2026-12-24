# Where we are

**Now: chapter 2, The sound engine.** Updated 2026-12-24.

## Next step

The owner tries steps 3 (tempo and key lock) and 4 (scratching) of [the engine plan](engine/SPEC.md) in the new Mac version, with the tempo and the beats found by themselves and a disc that goes on turning after a push. Steps 1 and 2 are in `main`. Step 5 (loop sizes, automatic loop, beat jump, nudge and slip) is in the newest Mac version too.

## Waiting for the owner

- Play for 30 minutes. "late blocks" and "Mac overloads" in the window must both stay at 0.
- Load a few tracks without saved beats: are the lines on the kicks at the start and at the end of the track? Is the strong line on the first beat of the bar?
- On a CDJ, with a loop on: pull the first kick back with the wheel. Do you hear what is before the loop, or its end?

## Last things done

- Drew the middle of the player as parts to print: two bearing seats, the holder of the angle chip and arms to the four screws of the wheel, with small samples to try first, and steps to measure the wobble and set the distance to the chip. The cable from that chip had two different plugs in our plans: [one cable that fits both ends](prototypes/wheel-mount/CABLE.md). Checked by calculation only: nothing is printed. [How to print and try it](prototypes/wheel-mount/README.md).
- Joined the study of the outside, [the plan of the inside](hardware/inside/README.md) and the 190 mm wheel into one 3D model of a player, ahead of chapters 7 and 8. Nothing collides, every screw is in reach and the box opens. With the test sound card inside, the front edge is 45 mm high in place of 33. Change one size, and the model, the drawings and the A4 pages are made again. Checked by calculation only: nothing is bought, measured or decided. [The model, and what is only a guess](hardware/player/README.md).
- Added the [performance audit](engine/SPEC.md#performance-audit) to the plan for step 6.
- Built step 5: halve and double a loop, an automatic loop, beat jump, a nudge with the edge of the wheel, and slip. The first attack found nothing wrong in slip, and five faults in the rest, two of them clicks with key lock. They are repaired, except for a small click when Play is pressed in the middle of a nudge, which we accept. The second attack found nothing serious. [What we built and measured](chapters/02-the-sound-engine/README.md#step-5-loop-sizes-jumps-nudge-and-slip). 80,000 random scripts of jumps and 20,000 of slip follow the rules. Not tried by the owner yet.
- The owner tried the Mac window, in an early version with steps 1 to 4: "really good". Steps 1 and 2 are merged.
- The test window finds the tempo, the beats and the first beat of the bar by itself. The lines come first, and the strong ones when the AI model is done. The rest works without the model. Someone who didn't build it attacked it, and most of the faults are repaired. [How well it works, and where it fails](engine/notes/06-beat-finder.md). Beats that are found or corrected come onto the deck at once, also while it plays, and the place, the cue point and the loop stay ([rule 23a](engine/SPEC.md)). Not tried on the Mac yet.
- Updated the [Mac checks](engine/SPEC.md#how-we-measure). Compare the first run with the next one to see how much time reusing compiled libraries saves.
- Joined scratching (step 4) with the final loops, tempo and key lock. The owner scratched real music with this engine in a browser: really good. The second attack found one serious fault, a chirp when a moving hand lets go. It is repaired: a hand that goes along with the music now lets go without any change in pitch ([rule 59](engine/SPEC.md)).
- Built the disc that goes on turning after a hard push on a trackpad ([rule 70a](engine/SPEC.md)). Someone who didn't build it attacked it: nothing serious, and two annoying faults are repaired. A finger that turns round and leaves within 10 ms can still push the wrong way, because the trackpad hasn't said so yet. Not tried on the Mac yet.
- Took a repair out of our key lock that put held basses and chords out of tune. [What it changed](engine/notes/03-key-lock-measures.md#with-held-pads-and-without-the-kick-repair).
- Finished the tests of tempo and key lock (step 3): 20,000 random button scripts in each of four tests found no fault in the deck. [What key lock still does badly](engine/notes/03-key-lock-measures.md).
- The owner chose the blend of a loop by ear, in two blind tests: [10 ms](engine/notes/02-loop-blend.md#what-the-owner-heard).
- Built step 2: loops, with a blend that ends on the beat. Three rounds of attacks by two models from different companies: the last one found nothing serious. [What we built and measured](chapters/02-the-sound-engine/README.md#step-2-loops).
- Built step 1: the engine reads a track, plays, pauses and cues it, in a plain window for the Mac. Three rounds of attacks by two models from different companies. [What we built and measured](chapters/02-the-sound-engine/README.md#step-1-play-pause-and-cue).
- Finished step 0 of the engine: the interface, the test bench and the test tracks. Read [how Mixxx and OpenDeck do it](engine/notes/01-play-and-cue.md).
- Wrote the plan for building the engine, chose to write our own, and wrote the lesson of chapter 2, with an engine you can play.
- Decided to prepare tracks in our own Mac app. The player finds only the beat lines when a track was not prepared.
- Put key lock, scratching, filter and effects in version 1, and left sync and the crossfader for later.
- Tried a beat finder on ten songs and chose it as the first candidate for chapter 3.
- Chose loops with quantize for version 1, and left hot cues for later.

## What exists

The sound engine with Play, Pause, Cue, loops, tempo, key lock, scratching, beat jump, nudge and slip, its test bench, and a test window for the Mac, all in `engine/`. A plan for the inside of the first box in `hardware/inside/`, and a 3D model of one whole player in `hardware/player/`. Files to print the middle of the player in `prototypes/wheel-mount/`. No wheel yet, and no parts bought. Buying starts in chapter 5.
