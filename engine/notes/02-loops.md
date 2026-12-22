# Loops in Mixxx and OpenDeck

Sources: Mixxx [`1a41440`](https://github.com/mixxxdj/mixxx/tree/1a4144019433aff4faf1cf75f41de92ce0b79ee7) (C++, GPL-2.0-or-later) and OpenDeck [`38a68a0`](https://github.com/audiodestrukt/freedj-3000/tree/38a68a09ee287a26723c95d5d0adee05d4261b75) (Rust, GPL-2.0-or-later). Ideas only, in plain words.

Three models read the source: Opus 5.6 Mixxx, Astra 6.3 OpenDeck, and Gemini Neon both. Nobody ran the programs or listened. Where it says "calculated", it is our own calculation. This note prepares step 2. Nothing here is decided yet.

## Summary

- **Take from Mixxx:** the blend that ends at the jump, so the first kick stays whole. Loop ends that can fall between two frames, with the leftover part carried into the next lap. Going back by whole loop lengths after a late Loop out. Joining the loop before key lock.
- **Take from OpenDeck:** Loop in also moves the cue point, as on a CDJ. The position on the screen stays inside the loop, also just after a jump.
- **Different from both:** a blend with a fixed length, a blend for a late Loop out too, and a loop of at least one beat with quantize on.
- **Still the real question:** why a loop without a click can sound "not really smooth". Below are the guesses and how to test each one.

## What each one does

| | Mixxx | OpenDeck | Ours |
|---|---|---|---|
| The moment of a press | The end of [the last block made](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L1186). The card's delay is not taken off | The [position on the screen](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L4949-L4955), which is an estimate | `heard`, which comes with each press |
| Quantize | [Nearest beat](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L735), each end by itself | Nearest line of [a steady grid](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2571-L2586), each end by itself | Nearest beat of the list |
| Loop out less than half a beat after Loop in | [Ignored](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L900) | Ignored, and [known as a fault](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/docs/design/link-loop-timing.md#L73-L78) | One beat long |
| The jump of each lap | A straight blend [before the end](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/readaheadmanager.cpp#L213). It lasts [as long as the last read](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/readaheadmanager.cpp#L219), so it changes at every lap and can be 1 frame | [No blend](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1319-L1351) | A blend before the end, always the same length |
| Late Loop out | Back by whole loop lengths, but [cut hard](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/readaheadmanager.cpp#L235) | Back [to the start](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1341-L1349), so the beat is lost | Back by whole loop lengths, with a blend |
| Length after many laps | Right on average: the [leftover is carried](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/readaheadmanager.cpp#L195) | Whole frames. At 127 BPM, the 100th return is about 65 frames early (calculated) | Carry the leftover |

Neither project tests the sound of a loop: no click, no kick, no bass, no late press, no hundred laps.

## Traps

- **Nearly every Loop out is late.** A press takes effect a little after it was heard. So even a press exactly on the beat comes after the end of the loop. The late case is our normal case.
- **"60 ms late" needs care.** If the owner presses 60 ms after the beat and the engine needs 10 ms more, it must land 70 ms after the start. If not, the beat moves by 10 ms.
- **The first jump can differ from all the others.** If the press comes during the last 10 ms before the end, there is no time for a whole blend. It must not run into the first kick.
- **A late Exit.** The owner can press Exit just before the end, when the engine has already jumped. Then "without a jump" is impossible. Either it jumps forward again by one length, or the owner gets one more lap. Both must be tried by ear.
- **A loop near the edge of the decoded part.** Rule 24 falls to silence there. In a loop, what comes next is the start of the loop, which is there.
- **Pause just after a jump.** Rule 10 goes back to what was heard, which can be in the lap before. So the history has to know the jumps.
- **The start of the track.** There is nothing before frame 0 to blend in. Mixxx seems to read the wrong place when a loop starts just after it. Test starts at 0, 1, 100 and 440.
- **The end of the track.** `Beats::nearest` refuses a beat on the very end. That is right for a cue point and wrong for the end of a loop.
- **The same loop, set twice.** Mixxx once [missed the second one](https://github.com/mixxxdj/mixxx/pull/12739), because it looked for a change. A press is an event.
- **A new track.** It must forget the loop, also the start that was marked.

## Why "not really smooth"

First question for the owner: is it every lap, or only the first jump?

| Guess | Why | How to know |
|---|---|---|
| Ringing notes are cut off just before the beat, at every lap | On the track of our drawing, the two sounds blended there have nothing in common in a loop of 1 beat, and the level drops by 6 dB (calculated). In a loop of 4 beats they are much closer | Measure how alike the two sounds are. Listen to blends of 10, 20, 30 and 50 ms that end on the beat |
| 10 ms is too short for bass | It is half a turn of a 55 Hz note. The blend then leaves -47 dB between 300 and 3,000 Hz, and -106 dB with 20 ms (calculated). Our click test listens above 3,000 Hz and hears nothing | Add that range to the bench, and the level of the bass across the jump |
| The first jump comes too late, and its blend runs into the kick | See the traps | Measure the first and the second return apart, with presses early, on time and late |
| The line isn't exactly on the kick (real tracks) | A kick that starts 5 ms before the line has its attack inside the blend | Move both ends by -20 to +20 ms, and measure the first kick |

Ideas to try if fixed blends lose the blind test: a volume curve that depends on how alike the two sounds are, and a jump a little earlier or later, where they are most alike. A jump by a whole loop length keeps the beat wherever it happens.

## The interface

- `Press`: Loop in, Loop out and Exit. The readers disagree on one point: two presses for Out and Exit are safer when a button bounces, and one press that the engine decides can't be wrong because of an old picture on the screen.
- `Status`: no loop, a marked start, or a loop with both ends as fractions of frames.
- `Deck`: nothing new.

## To decide in step 2

What Loop in does during a loop. What Loop out does after an exit. When Cue keeps the loop. Whether quantize moves the end to a beat, or makes the length a whole number of beats.
