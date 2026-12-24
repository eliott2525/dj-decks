# Where we are

**Now: chapter 2, The sound engine.** Updated 2026-12-24.

## Next step

The owner plays for 30 minutes with the newest Mac version, `try-6a`. That test ends chapter 2. They tried steps 3, 4 and 5 of [the engine plan](engine/SPEC.md) on 2026-12-24 and [accepted them](DECISIONS.md#decided). Then comes chapter 3, the music library.

## Waiting for the owner

- Play for 30 minutes. "late blocks" and "Mac overloads" in the window must both stay at 0.
- Choose a screen, a body, and what the agents build next.
- On a CDJ, with a loop on: pull the first kick back with the wheel. Do you hear what is before the loop, or its end?

## Last things done

- Updated the [Mac preparation app](mac/README.md) ahead of chapter 3. Try clicking and dragging the same waveform on a Mac trackpad, then check the first beat by ear. It can now also [export tracks into a new folder](mac/README.md#test-export), to try the player before anyone writes to a real stick. And it has [a Mix view](mac/README.md#mix), a trial that decides nothing: two decks of the engine and the mixer above the list. One test on Linux joins all of it, with calculated sound and a pretend sound card: a beat corrected in the window is on the deck, the deck plays on during an export, and the player plays the copy on the exact frame. The app also passed [one run on a Mac of GitHub](mac/README.md#limits), without a person: a corrected beat, an export, and Mix with an output that exists only in software. No track was played on a deck there. Not tried by the owner, nor with real loudspeakers, headphones or a real stick.
- Prepared [the first start of a Raspberry Pi 5](engine/pi/README.md): one script checks the Pi, builds `deck-play` without `sudo`, finds the sound card, and keeps a record of each try, also when it fails. Tested on GitHub's ARM machines with pretend sound cards, never on a real Pi.
- Tried out the music library ahead of chapter 3, with throwaway programs beside the engine: the key, the waveform, a night of analysis, and a stick with 50,000 made-up songs. [What we advise, and what nobody has tried yet](research/library/README.md). Nothing is decided. That waits for chapter 3.
- Played whole nights with the real deck, decoder and library together, while a pretend stick was pulled out and held damaged files: every song that was in memory played on, and no saved correction was lost. [What we measured, and what is pretended](library/endurance/README.md#what-was-measured). Not tried with a real stick, a sound card, a Mac or a Raspberry Pi.
- Built step 6: the engine needs 40% less time for an average block and 35% less for the slowest one, and its sound is the same in every bit. The engine and its new player were each attacked twice, by agents that didn't build them. [What we measured](chapters/02-the-sound-engine/README.md#step-6-faster-and-lighter). It kept up in real time for 30 minutes on the server, without a sound card. Not tried on a Raspberry Pi: we have none yet.
- Built [`deck-play`](engine/play/README.md), which plays and times a track without a window, and compares two versions of the engine with one command. It now also [plays a song from a stick](engine/play/README.md#a-stick-from-the-mac) that the Mac library wrote, with the beats, the bar and the corrections that are on it. That whole way runs as a test on Linux and Linux ARM, in ordinary folders and on FAT32 and exFAT in image files. When asked to, it [looks for the beats of a track that nobody prepared](engine/play/README.md#a-track-that-nobody-prepared) while the track plays. Not tried with a real stick, a Mac or a Raspberry Pi.
- The test window finds the tempo, the beats and the first beat of the bar by itself, and the beats come onto the deck at once ([rule 23a](engine/SPEC.md)). We have now made the finder more accurate. On 720 hard made-up tracks that nobody had seen, it was wrong and "sure" 7 times without the AI model (38 before), and 649 answers were right (570 before). With the model, it is "sure" of more right answers, but its few wrong and "sure" ones stayed: 4 (3 before). On 79 real recordings there was 1 without the model (3 before) and none with it. A sure first beat is still wrong in 11 of 189 real pieces. [All results, and where it fails](engine/notes/06-beat-finder.md).
- Built step 5: halve and double a loop, an automatic loop, beat jump, a nudge with the edge of the wheel, and slip. The first attack found nothing wrong in slip, and five faults in the rest, two of them clicks with key lock. They are repaired, except for a small click when Play is pressed in the middle of a nudge, which we accept. The second attack found nothing serious. [What we built and measured](chapters/02-the-sound-engine/README.md#step-5-loop-sizes-jumps-nudge-and-slip). 80,000 random scripts of jumps and 20,000 of slip follow the rules.
- The owner tried the Mac window, in an early version with steps 1 to 4: "really good". Steps 1 and 2 are merged.
- Updated the [Mac checks](engine/SPEC.md#how-we-measure). Compare the first run with the next one to see how much time reusing compiled libraries saves.
- Joined scratching (step 4) with the final loops, tempo and key lock. The owner scratched real music with this engine in a browser: really good. The second attack found one serious fault, a chirp when a moving hand lets go. It is repaired: a hand that goes along with the music now lets go without any change in pitch ([rule 59](engine/SPEC.md)).
- Built the disc that goes on turning after a hard push on a trackpad ([rule 70a](engine/SPEC.md)). Someone who didn't build it attacked it: nothing serious, and two annoying faults are repaired. A finger that turns round and leaves within 10 ms can still push the wrong way, because the trackpad hasn't said so yet. Not tried on the Mac yet.
- Took a repair out of our key lock that put held basses and chords out of tune. [What it changed](engine/notes/03-key-lock-measures.md#with-held-pads-and-without-the-kick-repair). Finished the tests of tempo and key lock (step 3): 20,000 random button scripts in each of four tests found no fault in the deck. [What key lock still does badly](engine/notes/03-key-lock-measures.md).
- Built step 2: loops, with a blend that ends on the beat. Three rounds of attacks by two models from different companies: the last one found nothing serious. [What we built and measured](chapters/02-the-sound-engine/README.md#step-2-loops). The owner chose the blend by ear, in two blind tests: [10 ms](engine/notes/02-loop-blend.md#what-the-owner-heard).
- Built step 1: the engine reads a track, plays, pauses and cues it, in a plain window for the Mac. Three rounds of attacks by two models from different companies. [What we built and measured](chapters/02-the-sound-engine/README.md#step-1-play-pause-and-cue).
- Read [how Mixxx and OpenDeck do it](engine/notes/01-play-and-cue.md), and wrote the lesson of chapter 2, with an engine you can play.
- Decided to prepare tracks in our own Mac app. The player finds only the beat lines when a track was not prepared.
- Chose version 1: loops with quantize, key lock, scratching, filter and effects. Hot cues, sync and the crossfader come later.
- Tried a beat finder on ten songs and chose it as the first candidate for chapter 3.

## What exists

The sound engine with Play, Pause, Cue, loops, tempo, key lock, scratching, beat jump, nudge and slip, its test bench, a test window for the Mac, and a player without a window for Linux, all in `engine/`. The first versions of the music library (`library/`), of a Mac app that prepares tracks and mixes two decks (`mac/`), and of the sound of the mixer (`mixer/`). No wheel yet, and no parts bought. Buying starts in chapter 5.
