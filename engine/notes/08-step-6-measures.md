# What step 6 measured

This is the record of [the performance audit](../SPEC.md#performance-audit): what we measured, what we changed, and what we tried and left out. The short version is in [the chapter](../../chapters/02-the-sound-engine/README.md#step-6-faster-and-lighter). What Mixxx and OpenDeck do is in [the note before this one](07-performance.md).

- **Before:** commit `61c5302`, the end of step 5. **After:** commit `9221f01`.
- **Machine:** the shared server, an Intel i5-10505 with 12 threads, Ubuntu 26.04, Linux 7.0, power setting `powersave`. Nothing else heavy ran on it.
- **Build:** Rust 1.100.1, the ordinary `--release`, for any x86-64 processor.

## Do it again

    engine/play/before-after.sh --rounds 3

It builds both versions with [the same tool](../play/README.md), plays the script `everything` with both in turns, and writes `compare.txt`. The bench, for each version: `cargo run --release -p deck-bench` in its `engine` folder.

## Before and after

Times in µs. Each number is the middle one of three rounds, and in each round every block keeps its fastest time of 5 runs. Track: `made-up`, a card of 48 kHz.

**Blocks of 256 frames,** which last 5,333 µs:

| What the deck does | Average block, before | After | Slowest, before | After |
|---|---|---|---|---|
| Play | 7.8 | 5.8 (-26%) | 11.6 | 9.6 (-17%) |
| Tempo | 31.1 | 19.0 (-39%) | 83.9 | 67.8 (-19%) |
| Key lock | 105 | 59.3 (-44%) | 223 | 139 (-38%) |
| Key lock, while the tempo moves | 103 | 56.6 (-45%) | 230 | 140 (-39%) |
| Tiny loops | 28.9 | 19.7 (-32%) | 224 | 130 (-42%) |
| Tiny loops with key lock | 106 | 59.8 (-44%) | 266 | 174 (-34%) |
| Beat jumps | 65.1 | 38.8 (-40%) | 231 | 138 (-40%) |
| Slow scratch | 46.8 | 41.7 (-11%) | 83.4 | 74.8 (-10%) |
| Fast scratch | 55.3 | 51.1 (-8%) | 81.8 | 75.0 (-8%) |
| Nudge with key lock | 160 | 85.1 (-47%) | 361 | 197 (-46%) |
| Slip | 97.0 | 61.1 (-37%) | 276 | 195 (-29%) |
| All of it together | 146 | 85.9 (-41%) | 627 | 407 (-35%) |
| **The whole script** | 82.2 | 49.7 (-40%) | 627 | 407 (-35%) |

**Blocks of 64 frames,** which last 1,333 µs. Key lock calculates a whole piece in one of about 8 blocks, so the slowest block takes more of its time here:

| What the deck does | Average block, before | After | Slowest, before | After |
|---|---|---|---|---|
| Play | 2.6 | 2.1 (-19%) | 7.9 | 7.6 (-3%) |
| Tempo | 9.0 | 6.0 (-34%) | 27.5 | 26.2 (-5%) |
| Key lock | 27.1 | 15.5 (-43%) | 205 | 128 (-38%) |
| Key lock, while the tempo moves | 26.5 | 14.9 (-44%) | 208 | 128 (-39%) |
| Tiny loops | 8.4 | 6.1 (-28%) | 202 | 122 (-40%) |
| Tiny loops with key lock | 27.5 | 15.9 (-42%) | 234 | 162 (-31%) |
| Beat jumps | 17.1 | 10.7 (-38%) | 204 | 124 (-40%) |
| Slow scratch | 12.9 | 11.8 (-9%) | 25.7 | 24.4 (-5%) |
| Fast scratch | 14.9 | 13.8 (-7%) | 26.7 | 26.9 (+1%) |
| Nudge with key lock | 40.8 | 22.1 (-46%) | 240 | 142 (-41%) |
| Slip | 25.1 | 16.2 (-35%) | 217 | 141 (-35%) |
| All of it together | 37.6 | 22.5 (-40%) | 320 | 222 (-31%) |
| **The whole script** | 21.5 | 13.4 (-38%) | 320 | 222 (-31%) |

The thread that makes the sound used 1.6% of one core before, and 1.0% after.

**The bench,** four times each in turns. It tries harder cases, such as eight stops in one block of a 96 kHz file at +16%:

| | Before | After |
|---|---|---|
| Slowest block without key lock | 418 to 430 µs | 421 to 434 µs |
| Slowest block with key lock | 343 to 358 µs | 249 to 256 µs |
| Slowest block with a hand on the wheel | 154 to 167 µs | 152 to 169 µs |

So the first case is not faster. In each of the four turns it was even 1 to 2% slower. No hand presses Cue eight times in 6 ms, and it stays below 8% of the block, so we accept it. Blocks of a single frame at normal speed also take 1.5% more. All other numbers of the bench are the same as before: clicks, noise, false notes, places and beats.

**How sure is this?** When both sides were the same version, the averages of the sections differed by 0.5%, and by 2.1% at most. The slowest blocks differed by 1%, and by 3.9% at most in sections that take more than 20 µs. A smaller difference than that is no result. Two builds of the same engine, with small changes in the tool around it, differed by 0.8%, because the instructions then lie at other places in memory. So between two builds, less than about 1.5% is no result either.

**The same sound.** Each version gives the code `f481254e2e6e7e6a` for blocks of 256 frames, and `c5c3c8a8e907b563` for blocks of 64. That code comes from every bit of the output. It was the same on Intel, AMD and ARM. Random scripts say more, because they press what nobody thinks of: someone who didn't build it ran 428,000 of them, 18 billion frames, through the old and the new engine, on Intel and ARM. The sound was the same in all but 9. Those 9 are on a card with a rate of 50 Hz, which doesn't exist: there the new engine is right and the old one was not (see below).

## On other processors

GitHub's machines are shared, so these times are only a hint. The nudge was not yet faster in the first two rows.

| Machine | Average block of 256, before | After | Slowest, before | After |
|---|---|---|---|---|
| AMD EPYC 7763 | 88.8 µs | 59.9 µs (-33%) | 700 µs | 565 µs (-19%) |
| ARM Neoverse N2 | 75.9 µs | 53.0 µs (-30%) | 536 µs | 428 µs (-20%) |
| Apple Silicon, two virtual Macs | 57.7 µs | 41.1 µs (-29%) | 454 µs | 301 µs (-34%) |

The Raspberry Pi 5 has another ARM processor, a Cortex-A76. We read the instructions that Rust makes for ARM: NEON, its SIMD, is in the transform of the key lock, in the turning, moving and blending of its bands, and in the filter that reads between two numbers.

## In real time

`--to clock` makes each block when a real sound card would ask for it. There is no sound card in these runs, so they say nothing about one. Script `everything`, blocks of 256 at 48 kHz, and `--busy` threads that use the processor and the memory all the time.

| Where | How long | Priority | Late blocks, before | After | Slowest block, before | After |
|---|---|---|---|---|---|---|
| The server, 4 busy threads | 3 times 10 minutes | None | Not run | 0 | Not run | 4,604 µs |
| Four shared ARM machines, 2 busy threads, both versions in turns | 8 times 7.2 minutes each | Real-time | 0 | 0 | 600 µs | 470 µs |
| A shared ARM machine for each version, 2 busy threads | 30 minutes | None | 0 | 6 | 2,883 µs | 5,425 µs |
| A shared AMD machine for each version, 2 busy threads | 30 minutes | None | 0 | 0 | 2,513 µs | 3,830 µs |

- **The 6 late blocks:** 5 were left out because the thread woke up too late, by up to 7.5 ms. The blocks around them took 93 to 164 µs. One took 5,424 µs, while the tempo moved with key lock on. The same moments of the script were quick in all other rounds.
- **With a priority,** the thread woke up at most 0.4 ms late, in 115 minutes. So Linux caused those late blocks, as far as we can tell: the engine was the same.
- **Without a priority, the slowest block says more about the other programs than about ours.** Any of them can stop our thread for a few milliseconds.
- With a priority, an average block took 80 µs before and 55 µs after: the middle of eight runs each. The runs before were between 75 and 85 µs. The runs after were between 48 and 59 µs, except for one of 78 µs that we can't explain. Those machines are shared.
- In all runs: no memory reserved while playing, no frame missing, no broken number. Without a priority, some movements of the hand came late (up to 264 in 30 minutes), because the thread that plays the hand also had to wait.

**The Mac window.** GitHub's Mac test of the final version counted 373 late blocks in its window, more than any version before. So we let the window of before and the one of after play the same test in turns, 12 times each, on two virtual Macs. Before: 1,019 late blocks in all, and 3 runs without any. After: 847, and 4 runs without any. The Macs stopped their own sound 29 and 19 times. So the late blocks there come from those shared Macs, and say nothing about step 6. The 30 minutes on the owner's Mac will.

## What we changed

One change is one commit. Each one keeps every bit.

**Key lock**

1. The transform that splits the sound into bands works on two halvings at a time, in an order where four numbers fit in one instruction. This alone is about half of the gain.
2. The sound that comes in is cleaned (no number that isn't one, none too large) as one row, and the window is applied without a check for each number.
3. The energy of all bands is measured once. It was calculated again for each question about it.
4. The bands turn in one pass, after the peaks are known.
5. Two whole pieces are blended without a division for each number.

**The deck**

6. Places at normal speed are counted with numbers of 64 bits where they fit. The old ones had 128 bits, which the processor puts together from two halves.
7. The places of a whole run of frames are calculated together, and the filter for a steady speed is chosen once.
8. The path of the wheel's edge is asked once for each frame, and not three times.
9. The end of the track is looked for only when it can be near.
10. The state of the hand isn't copied for each frame, and one frame doesn't clear the room of a whole block.
11. With the edge of the wheel turning, the deck looks for the next jump of a loop only when it can be near, and it remembers when the next blend ends. Both were calculated again for each frame.

## What we tried and left out

| We tried | Result | Choice |
|---|---|---|
| One unit for the compiler instead of 16 (`codegen-units = 1`) | -1 to +3% | The ordinary build |
| Link-time optimization, thin | -3 to 0% | The ordinary build. It gains only where the time is short anyway |
| Link-time optimization, fat | -5 to +1% | The same |
| Stopping at once at a panic (`panic = "abort"`) | -3 to 0% | The same |
| For processors with AVX2 only (`x86-64-v3`) | -8 to -22% | Not for us: the Raspberry Pi doesn't have it, and the Mac neither. Building for its own processor (`cortex-a76`) can only be tried on a Pi |
| The SIMD of the library that reads files (`opt-simd`) | AAC 15 to 21% faster, the rest the same | Left out. It changes the last digits of AAC files, and a whole track already takes 0.4 s |
| Bands in groups of four, real and imaginary parts apart, a gap of 2 KB between the lists, a faster search for kicks, our own remainder, another first pass for ARM | Nothing that repeats | The simpler code |

These numbers are cycles of the processor for one block, in six kinds of playback.

**Not tried, because the sound would change in its last digits:** our own sine and angle for the bands, which now take the largest part of the key lock's time. And calculating one piece over several blocks: that would lower the slowest block most, but it changes how key lock reacts. Both are ideas for the day when a Raspberry Pi is too slow.

## How long a build takes

One line changed in `core`, three times, on the server:

| | Development | Release |
|---|---|---|
| From nothing | 21.9 s | 13.3 s |
| Nothing changed | 0.1 s | 0.1 s |
| One line changed | 1.5 to 3.1 s | 8.5 to 11.9 s |
| One line changed, twice, without reusing compiled work (`CARGO_INCREMENTAL=0`) | 10.8 and 18.2 s | |

So the development build does reuse what is already compiled. The release build does that only for whole libraries, which is what Cargo chooses by itself, and it makes the fastest program. The tests of `core` are ready 6.7 s after a change of one line.

## Files

A made-up track of 5 minutes at 44.1 kHz:

| File | First sound can play after | Whole track read in |
|---|---|---|
| MP3 | 1.0 ms | 0.40 s |
| AAC | 1.1 ms | 0.39 s |
| ALAC | 1.2 ms | 0.79 s |
| FLAC | 0.6 ms | 0.24 s |
| WAV | 0.4 ms | 0.11 s |
| AIFF | 0.4 ms | 0.12 s |

## Memory

| Sound card | Engine and `live`, before | After |
|---|---|---|
| 44.1 kHz | 9.70 MB | 9.87 MB |
| 48 kHz | 8.24 MB | 8.41 MB |
| 96 kHz | 12.18 MB | 12.27 MB |
| 192 kHz | 20.45 MB | 20.53 MB |

The engine alone reserves 9.32 MB in 236 pieces at 44.1 kHz, all of it before it plays. While it plays, it reserves nothing. The new transform needs its tables in another order, which costs up to 0.2 MB. The limit of 20 MB is for the engine alone. At 192 kHz it was at 19.6 MB, and 0.09 MB comes on top. The track itself comes on top: 21 MB for each minute at 44.1 kHz.

## What stays

- **One mistake was old, and is repaired.** With a wheel that asks for less than one frame of smoothing, the edge or the hand could lead the track to a wrong place. No wheel of ours asks for that: a trackpad has 14 ms, a real wheel 6 ms. This is the only change of the sound in step 6.
- **One test of the time fails on this server, before and after step 6.** Hands at eight times the speed, with slip on, on a card of 192 kHz: 10.5 to 11.0% of the block, where the test allows 10%. That is in the build for tests, which also checks every sum. In the real program it takes 6.7 to 7.0%, so we leave it. On GitHub, this test doesn't judge times.
- **More than eight sounds at once.** Ten presses of key lock within 12 ms, on a card of 8,000 Hz, fill all the places for sounds that fade into each other. One is then dropped. Old and new do the same.
- **After about 12 million years of playing,** a development build stops with an error, because the count of frames doesn't fit in its number any more.
