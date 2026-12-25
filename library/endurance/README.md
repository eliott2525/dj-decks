# Endurance

**Whole nights on the real deck, with the real decoder and the real library, while a pretend stick is pulled out, comes back, and holds files that are damaged. It shows whether a song plays on, whether the memory stays the same, and whether every correction is still there.**

Each part has its own tests. This one joins them: the [deck](../../engine/core) and its [two threads](../../engine/live), the [decoder](../../engine/decode), the library on the [stick](../store), and the [library on the Mac](../home).

## Try it

```sh
library/endurance/github-test.sh          # the tests, on GitHub's Linux and ARM machines
library/endurance/github-test.sh disk     # only the disk that gives errors
library/endurance/github-test.sh real     # only the 15 minutes on the real clock
library/endurance/github-test.sh long     # all of it: the long nights, the disk that gives errors, and 15 minutes on the real clock
```

On your own machine, in the folder `library`:

```sh
cargo test -p decks-endurance
cargo run --release -p decks-endurance -- night seed=7 changes=400
cargo run --release -p decks-endurance -- real seconds=900
```

In `night`, the same seed gives the same songs and the same presses. A night that fails says its seed, the change and the moment.

## Three ways to look

**`night`, on a pretend clock.** Two real decks get the same presses at the same moments. The first one plays what the decoder reads from the stick. Its twin plays the same songs from memory, and never hears of a stick. Every frame of sound, and everything that the decks report, must be the same in every bit. So nothing that happens to the stick can change the sound without being seen. During the night:

- another song goes on the deck, often over one that plays, and sometimes over one that never got to play
- the hands use tempo, key lock, loops, jumps, slip, cue, quantize, the wheel and its edge
- files that can't be played are refused, and files that are cut or damaged play what is left of them
- songs are opened and forgotten again at any moment of the decoding
- the beats are corrected on the player, with and without a stick
- the stick is pulled out and comes back, sometimes after a visit to the Mac

After each song, only the one on the deck may be in memory, no decoder may go on, and no file may stay open. In a night of 100 songs or more, the memory may not grow either. What the deck, the decoder, the library and the test hold is counted exactly, and may grow by 3 MB from the second quarter of the night to the last one. The memory of the whole program, as Linux sees it, may grow by 100 MB: it goes up and down by 50 MB, because memory that is free isn't always given back at once. After each return of the stick, the beats of all songs must be those that were said last.

**`real`, on the real clock.** One thread asks for a block of sound every 5.3 ms, as a sound card does. The other one reads the stick, corrects, opens good and bad files, and pulls the stick out. A silence of more than 20 ms is a hole, and there may be none. The two MP3s are silent for a moment in every half second, so there it has to be longer than that. No block may be ready more than 250 ms after its moment. That is far too late for a real card, but GitHub's machines are shared and stand still by themselves. So the program prints how many blocks were late, and only the owner's own machine can say whether that is good enough. The hands only do here what never makes a deck silent.

**`pulled`, with a disk that Linux can't read any more.** It only runs on GitHub's machines, on disks that it made itself, and as slow as a stick: each read takes 10 ms longer. The disk stops working after the song is in memory, in the middle of its file, or at any moment while the deck already plays it and the rest is still being read. The song must play on without any change, to its end or to the place where the disk stopped. A correction can be interrupted in the middle of saving. When the player said that it is saved, it must be there after the disk was repaired, and so must all older ones.

The tests also break six things on purpose, one at a time, to prove that a night notices them: one silent block, songs that stay in memory, other memory that grows by 100 KB with each song, files that stay open, a correction that is lost, and a player that shows the beats of the program in place of the owner's.

## What is pretended

- **The songs.** The program makes them: notes and noise in WAV, AIFF, FLAC and MP3. No music is needed.
- **The beats.** They are known, and nobody calculates them. That has [its own tests](../../engine/beat-finder).
- **The clock**, in `night` and `pulled`. The decoder is always given time to be 10 seconds ahead, so these two say nothing about speed. `real` does.
- **The stick.** In `night` and `real`, pulling it out takes its folder away, but a file that is open can still be read. In `pulled`, Linux itself gives the errors. Neither one is a USB port: nobody can see here how long a real one takes to give an error. The part that finds, mounts and repairs a stick, [`stick`](../stick), isn't used: it has [its own tests](../torture).
- **The sound card.** There is none.

What both decks do wrong in the same way can't be seen here either. That is the work of the [engine's own tests](../../engine/SPEC.md#how-we-measure).

## What was measured

On 2026-12-24, on GitHub's Linux and Linux ARM machines ([the nights and the disk](https://github.com/eliott2525/dj-decks/actions/runs/51590001666), [the real clock](https://github.com/eliott2525/dj-decks/actions/runs/51595863333)):

| | Sound | Real time |
|---|---|---|
| 18 nights of 400 songs, two decks compared | 30.9 hours | 15 minutes on two machines |
| The disk that gives errors, 240 rounds on FAT32 and exFAT | 98 minutes | 5 minutes on two machines |
| The real clock, one evening on each machine | 30 minutes | 30 minutes |

- **The sound** was the same as that of the deck without a stick, in every bit, while the stick was pulled out 2,066 times and the hands pressed 149,000 buttons.
- **The memory** that the program holds grew by at most 0.1 MB from the second quarter of a night to the last one, which is 200 songs.
- **The corrections** that a player had saved were all there: 2,037 in the nights, and 61 on the disk that stopped while they were being saved. 19 others gave an error, as they should. One of those was on the disk after all, whole.
- **The real clock:** no hole, no frame that came too late from the decoder, and no late block. The slowest block took 12% of its time. 248 songs went on the deck. Their files were on the fast disk of the machine, so this says nothing about how long a stick needs.

## What we found

- **Half an AIFF is refused** as "not a supported audio file". Half a WAV or FLAC plays what is there. The library that reads AIFF first looks for what comes after the sound, and the file has ended there.
- **A stick that is pulled out in the middle of loading looks like a file that is cut.** What was read plays to its end. But the decoder says `cut` for both, so a player that wants to tell them apart has to look whether the stick is still there.
- **A stick that already fails when a song is chosen gives an error at once**, "cannot read file", also when the start of the song could be read. The decoder looks at the end of a file first.
