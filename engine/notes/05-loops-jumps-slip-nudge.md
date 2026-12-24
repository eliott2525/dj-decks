# Loop sizes, automatic loop, beat jump, slip and nudge: Mixxx, OpenDeck and the CDJ-3000

Sources: Mixxx [`1a41440`](https://github.com/mixxxdj/mixxx/tree/1a4144019433aff4faf1cf75f41de92ce0b79ee7) (C++, GPL-2.0-or-later), OpenDeck [`38a68a0`](https://github.com/audiodestrukt/freedj-3000/tree/38a68a09ee287a26723c95d5d0adee05d4261b75) (Rust, GPL-2.0-or-later), and the public manuals of the [CDJ-3000](https://downloads.support.alphatheta.com/manuals/dj-players/CDJ-3000/CDJ-3000_DRI1586A_manual.pdf), [CDJ-3000X](https://gzhls.at/blob/ldb/1/d/1/e/4753b69cac3adbf61d9d8940be0d5df6ee0b.pdf) and [XDJ-RX3](https://downloads.support.alphatheta.com/manuals/all-in-one-dj-systems/XDJ-RX3/XDJ-RX3_DRI1702C_manual.pdf). Ideas only, in plain words. Page numbers without a name are those of the CDJ-3000 manual.

Three models read, all Opus 5.6: one Mixxx for loops and jumps, one Mixxx for slip and nudge and OpenDeck for everything, one the manuals and what DJs write in public. One of them wrote this note, and checked again in the source and the manual what the drafts disagreed on. Nobody ran the programs or touched a player. "Calculated" means a small calculation of our own, "by reading" a conclusion from the code. This note prepares step 5. **The proposals are those of the readers.** What we choose is in [`SPEC.md`](../SPEC.md). Rule numbers are its rules 1 to 70. Hot cues are left out, because version 1 has none.

## Summary

- **Halving:** the start stays, the end moves. A place past the new end goes back by whole new lengths, at once. OpenDeck goes to the start instead, and loses the beat.
- **Automatic loop:** from the nearest beat. If that beat is still ahead, the track plays into the loop.
- **Beat jump:** a distance, worked out in the engine at the frame where it happens. It is in time whenever it is pressed. In a loop, the loop moves.
- **Slip:** needs a *ghost*, the place where the track would be. It must follow the tempo, and on a CDJ it also goes on during a pause.
- **Nudge:** a distance too. In both programs something else decides how strong it is: the block size in one, the time that the push takes in the other.
- **For all of them:** a press that comes right after a jump still hears the sound from before it. That is where most of the hidden faults will be.

## 1. Halve or double a loop

| | Mixxx | OpenDeck | CDJ-3000 |
|---|---|---|---|
| What moves | [The end](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1588-L1595), or [the start](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1596-L1600) as an option | [The end](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2110-L2125) | Not said. Each press halves or doubles "the loop length" (page 56) |
| Place past the new end | [Back by whole new lengths](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L2006-L2012), at the next read | [To the start of the loop](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1341) | Not said |
| The sound of that jump | A [hard cut](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/readaheadmanager.cpp#L218-L266): the blend is as long as what is left before the jump, and that is nothing | No blend | Not said |
| Sizes | [1/32 to 512](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L26-L27). At a limit [nothing happens](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1729-L1741) | 1/32 to 512. At the smallest, the key ends the loop (by reading) | On the screen [1/16 to 32](https://downloads.support.alphatheta.com/software_info/dj-players/CDJ-3000/CDJ3000_MIDI_Message_List_J108.pdf), also 1/3, 3/4, 3 and others |
| New end past the end of the track | [Nothing happens](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1644-L1663) | [Cut there](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2589), so no longer whole beats | Not said |
| A loop set by hand, off the beats | [Not changed](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1665-L1672), only the number on the screen | Becomes 4 or 8 beats (by reading) | Not said |

- **Whole lengths keep the beat.** Beat 6.3 of 8 becomes beat 2.3 of 4. Going to the start puts it 2.3 beats off.
- **Doubling makes no sound.** The place is still inside, and only the end is later. But the laps must be counted anew. In an odd lap, a count from the old beginning with the new length throws the sound one old length forward (calculated).
- **Mixxx [counts the end in the list of beats](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1634-L1642)** from the start. On live drums, half of a loop of 4 beats is then 2 real beats, and not half the time.

**Proposal.** The start stays. Go back by whole new lengths, with a blend, as for a late Loop out (rule 28). Count in beats when the loop is made of beats, and halve the length itself when it isn't. At a limit, or when the end doesn't fit in the track, a press does nothing, so the size on the screen stays true. The smallest size needs both a number of beats and our 10 ms: 1/32 of a beat is 10 ms at 187.5 BPM (calculated).

## 2. Automatic loop

| | Mixxx | OpenDeck | CDJ-3000 |
|---|---|---|---|
| Begins, with quantize | At [the nearest beat](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1509-L1517), also when it is ahead | At [the beat before](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2546) | "From the point where you pressed" (page 54). Loop-in points go to "the closest beat position" (page 61). That this holds for the 4 BEAT button too is our reading |
| Without quantize | [Exactly here](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1617-L1624) | The beat before | Not said |
| Shorter than a beat | At the nearest [multiple of its size](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1519-L1536) | The beat before | Quantize can use steps of 1/8, 1/4, 1/2 or 1 beat (page 74) |
| A loop is on | Another size [keeps the start](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1318-L1329) | The same. The same size again ends the loop | The 4 and 8 BEAT buttons halve and double (page 56) |
| Doesn't fit in the track | [Nothing](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1646-L1662), without a message | Cut at the end | Not said |
| No beats | It invents [60 BPM](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1297-L1300) | Nothing | Not said. The XDJ-RX3 takes 120 BPM (its page 65) |
| Moves the cue point | No | No | Not said. The Loop in button does (page 51) |

- **How Mixxx came to the nearest beat.** With the beat before, a press a little early gave a loop [one beat too early](https://github.com/mixxxdj/mixxx/issues/6046). With the nearest one, the deck first [jumped forward to it and lost its time](https://github.com/mixxxdj/mixxx/issues/6182). Now the track [plays into the loop](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1993-L1997), as rule 34 does for a cue point before the loop.
- **Half a beat goes wrong in OpenDeck** (by reading). Pressed at 0.7 of a beat, its loop is already over and it goes to the start: 0.2 beat off, 94 ms at 128 BPM (calculated).
- **Exit pressed again** starts the loop again [from the loop-in point](https://downloads.support.alphatheta.com/manuals/dj-players/CDJ-3000/CDJ-3000_DRI1586A_manual.pdf) (page 56). With quantize on there can be "a slight delay" while it waits for the beat (page 85). OpenDeck keeps the loop for that too. Our rule 29 forgets it.

**Proposal.** The nearest beat of rule 18, from the place that was heard. Below one beat, the nearest multiple of the size, as in Mixxx. If the end is already past, whole lengths as in point 1. With fewer than two beats in the list, nothing. With a loop on, another size keeps the start. The same size again must not end the loop, or a contact that bounces undoes it.

**The readers disagree** on a loop that doesn't fit: do nothing, or halve it until it fits. Mixxx users [ask for the second](https://github.com/mixxxdj/mixxx/issues/13433). Cutting it at the end is wrong either way: a loop of 3.6 beats runs out of time.

## 3. Beat jump

| | Mixxx | OpenDeck | CDJ-3000 |
|---|---|---|---|
| Pressed between two beats | Keeps [the part of the beat](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/track/beats.cpp#L500-L527), [without quantize](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1819-L1823) | Keeps the place between the beats | "From the point where you press the button" (page 62) |
| When | At the next block, with a [blend of one block](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L1158-L1163) | When the new sound is ready, up to 40 ms, then a blend of 4 ms. The wait is counted | Not said |
| In a loop | [The loop moves](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1813-L1817). The sound moves [only if it is then outside](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/loopingcontrol.cpp#L1894-L1896), by whole loop lengths | The sound moves, and [leaves the loop](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1803-L1815) if it lands outside | "The loop moves" (pages 62 and 63). Whether the sound moves at once isn't said |
| Past the end | [Stops at the end](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L1418-L1419) | Stops at the end | Not said |
| Before the start | Silence until the track begins | Stops at 0, so the beat is lost | Not said |
| Two quick presses | In one block, the second [replaces the first](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L413-L423) (by reading) | The same, [one place for one distance](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L516) (by reading) | Not said |
| Paused | The place moves, without a sound | The same | Not said |
| Hand on the wheel | It jumps, and the hand [goes on from there](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/positionscratchcontroller.cpp#L316-L333) | Not checked | Not said |
| Sizes | 1/32 to 512 | [1/2 to 64](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/settings.rs#L177) | 1/2 to 64, from the factory 16 (page 74) |

- **Why a distance.** OpenDeck first worked out the target from the place on the screen. It landed [about 23 ms off](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/CHANGELOG.md#L371), different each time. Now [only the distance is sent](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L175), and they measured 0.3 ms ([#93](https://github.com/audiodestrukt/freedj-3000/pull/93)). In a loop it still uses the old way.
- **Mixxx's rule for a loop can't be guessed.** In a loop of 8 beats, a jump of 4 moves the sound by 8 beats from beat 1.5, and not at all from beat 5.5 (calculated).
- **The size of a jump is its own number** in all three, apart from the size of the loop.

**Which distance, when the beats aren't even?** With a steady tempo there is no question. On live drums the drafts disagreed. This is how late the next kick comes when the old beat lasts 500 ms and the new one 505 (calculated):

| Pressed at | Keep the part of the beat | Keep the distance to the nearest beat | Keep the distance to the next beat |
|---|---|---|---|
| 0.1 of the beat | 4.5 ms | 5 ms | 0 |
| 0.3 | 3.5 ms | 5 ms | 0 |
| 0.5 | 2.5 ms | 5 ms | 0 |
| 0.7 | 1.5 ms | 0 | 0 |

One draft proposed the nearest beat. That is exact only in the second half of a beat. The distance to the next beat is always exact for the kick that comes. It has one trap: right after a beat, when the new beat is the shorter one, it lands *before* the kick that was just heard, and plays it twice. So in the first milliseconds after a beat, the distance from that beat must count, and the difference falls on the next kick.

**Proposal.** At once, without quantize, with a blend that doesn't cut the attack of a kick. Round the distance to whole frames and carry the rest, or the output is no longer the file and many jumps add up. Presses add up, each from the target of the one before. In a loop, start, end and sound move by the same distance and the lap goes on. A jump that leads out of the track does nothing. Paused, it moves the place without a sound, and the deck no longer stands at its cue point.

**The readers disagree** on a jump under the hand: Mixxx jumps, two of us would do nothing. A target that isn't decoded yet is open too: keep playing here until it is, or fall silent and stay in time as in rule 24.

## 4. Slip

| | Mixxx | OpenDeck | CDJ-3000 |
|---|---|---|---|
| Comes back | When Slip is [switched off](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L1287-L1303). Only its loop roll and reverse roll do it at the release | At the [release of the wheel](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2673-L2680) or [at Exit](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2612) | "When you end the operation". Slip stays on until it is pressed again or a track is loaded (pages 64 and 65) |
| When | At once | At once | To "the exact point the track would have reached". Page 61 says that quantize keeps slip in rhythm, not how |
| Tempo moves meanwhile | The ghost keeps [the speed at the press](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L1294) | In a loop it follows. Under a hand it is [frozen at the touch](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2662-L2667) | Not said in so many words. "Would have reached" only works if it follows |
| Pause | The ghost goes on, but the deck [stays paused](https://github.com/mixxxdj/mixxx/pull/17615) at the return | In a loop, the ghost stops | **The ghost goes on.** *Slip Pause*, in Vinyl mode only (page 64) |
| A loop that was on before Slip | The ghost [goes round it](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L1319-L1333) | The ghost [leaves it](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1935-L1938) | Only a loop that *starts* with Slip on is described |
| Beat jump | The ghost stays where it was | [The ghost is forgotten](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1819-L1820) | Not in the list of slip operations (page 64) |
| Slip off in the middle | Jumps to the ghost | [Stays, no jump](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1939-L1941) | Turns Slip off. Where the track goes isn't said |
| Screen | Two halves of the waveform (from bug reports) | A [violet line](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/renderer.rs#L1455) | Yellow line for the sound, white line for the ghost. The button blinks while slip is in use (page 65) |

- **A frozen speed costs the beat.** A tempo move of 1% during 4 beats of slip gives 19 ms at 126 BPM. Slip pressed in Mixxx during a nudge of 4% and held for 8 beats gives 152 ms (both calculated).
- **OpenDeck comes back the old way,** to a place that the window works out from its own clock. By reading, that is the fault that put its beat jumps 23 ms off. Its tests allow 150 ms, so they can't show it.
- **A scratch inside a slip loop** gives OpenDeck a new ghost from inside the loop, and the first one is lost (by reading).
- **A loop held by a finger:** on the CDJ-3000 a number of beats on the screen loops as long as it is touched (page 64).

**Proposal.** The ghost begins with the first slip operation (a loop, a hand, a pause) and ends with the last. A second one inside the first doesn't start a new ghost. It is calculated at each output frame, from the tempo and every nudge, and never read from the sound. The return is at once, with a blend as at the jump of a loop. If a beat of the ghost falls inside the blend, the blend ends on it, so the kick is whole. Pause follows the CDJ: Play then comes back at the ghost. Cue and a new track end it, because the DJ asked for an exact place.

## 5. Nudge

| | Mixxx | OpenDeck | CDJ-3000 |
|---|---|---|---|
| Wheel | The speed gets [a tenth of the average of the last 25 blocks](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/ratecontrol.cpp#L376) | Each of 90 ticks a turn [adds 0.2%](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1611), up to 50% | Clockwise is faster. "Stop turning it to resume the normal playback speed" (page 49) |
| After the hand | 145 ms with blocks of 256, 580 ms with 1,024 (calculated) | All of it stays for [150 ms](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2696), then drops at once | Not said |
| Keys | [4%, or 2%](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/preferences/dialog/dlgprefdeck.cpp#L21) for the fine pair, while held | A stick, up to [8%](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/gamepad.rs#L31) | Not in the part we read |
| Which part of the wheel | The edge, or the whole wheel in CDJ mode | The same | The same (page 49) |
| Paused | The wheel searches | The same | The wheel moves the pause position (page 49) |

- **Mixxx: the block size changes the strength.** On a DDJ-400, a quarter turn in 0.3 s moves the track by up to 84 ms with blocks of 256, and by 334 ms with 1,024 (calculated from [its script](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/res/controllers/Pioneer-DDJ-400-script.js#L464)).
- **OpenDeck: a slower push moves the track more.** The same quarter turn gives 13 ms in 0.3 s and 20 ms in 0.6 s (calculated).
- **Owners of the CDJ-3000 test it by distance:** two equal tracks, both wheels turned by the same half turn, do they still match? Several found the bend [too strong](https://forums.pioneerdj.com/hc/en-us/community/posts/900001462003-CDJ-3000-jog-wheel-pitch-bend-issue) (people say, read by one of us). [Firmware 1.20](https://downloads.support.alphatheta.com/firmwares/dj-players/CDJ-3000/CDJ-3000-Firmware-Change-History-Ver322-en.pdf) improved the "pitch bend sensitivity". Nobody gives a number.
- **Pitch.** With key lock on, both programs keep the pitch. Without it, 2% is 34 cents and 4% is 68 (calculated).

**Proposal.** The way of the wheel's edge, in seconds of music, times a small fixed number, is added to the place, along the path of rules 55 to 58. The deck's own speed goes on. So the same angle always gives the same shift, a lost report does no harm, and it ends with the hand. Start at 1/20 and let the owner try 1/50 to 1/10: a quarter turn is then 22.5 ms (calculated). Two keys can be a fixed speed while held, 2%. A nudge isn't a hand on the track: no silence, no end of a loop, key lock stays on. It moves the ghost too, because it corrects the time against the other deck.

## 6. What goes wrong in bug reports

For whoever tries to break ours. All of these are Mixxx, unless another name stands there.

| What people saw | What to try on ours |
|---|---|
| Halving in the second half of a loop, or moving a loop past itself, put the deck [out of time by one block](https://github.com/mixxxdj/mixxx/issues/11381). Only with the tempo away from 0%. Sound that was already read was thrown away. Repaired | Both halves, at 0% and +6%, several block sizes, with and without key lock |
| Jumping quickly with a loop on [ends the loop or leaves it](https://github.com/mixxxdj/mixxx/issues/12901). For one person it went away with a block of 1.3 ms, and at 20 ms there were clicks. Open. By reading: the second press thinks that the sound is outside the moved loop | 20 jumps in a second in a loop. Whether the loop moves must depend on the loop being on, never on where the sound is |
| The sound [escapes from a very short loop](https://github.com/mixxxdj/mixxx/issues/16889) and is caught again when the loop grows. Open | Loops of 1/32 at blocks of 1 to 1,024, resized just before the end |
| Exactly on a beat, a rounding error took [the beat before](https://github.com/mixxxdj/mixxx/issues/7450), made a loop of 1 beat [2 beats long](https://github.com/mixxxdj/mixxx/issues/10541), and a jump of 1 beat [2 beats long](https://github.com/mixxxdj/mixxx/issues/10510) | Each press exactly on a beat, and a thousandth of a frame before and after it |
| With quantize on, jumps of 1/2 and 1/4 [did nothing](https://github.com/mixxxdj/mixxx/issues/10213): they were pulled back to the same beat | Small jumps with quantize on |
| With quantize off, the end still went to a beat, so the loop was [longer than asked](https://github.com/mixxxdj/mixxx/issues/6181) | The length of an automatic loop between two beats |
| Without limits, halving made [a high tone](https://github.com/mixxxdj/mixxx/issues/5857) and doubling ran past the end and stopped the track | Halve and double 100 times: no drift, no way out of the limits |
| Halving a loop that was off [moved the sound](https://github.com/mixxxdj/mixxx/issues/7793) | Every size button without a loop, and just after Exit |
| [Pops](https://github.com/mixxxdj/mixxx/issues/9200) and [holes](https://github.com/mixxxdj/mixxx/issues/13159) after a jump, because the new place wasn't in memory. A [gap](https://github.com/mixxxdj/mixxx/issues/8842) whose cause is still open | Jumps to a part that isn't decoded, forwards and back |
| At first a jump [left the loop](https://github.com/mixxxdj/mixxx/issues/8160), and people found that wrong. Now the loop moves, and people miss [jumping inside it](https://github.com/mixxxdj/mixxx/issues/16150) | A choice for the owner, not a test |
| Slip that waits for a second press [annoys people](https://github.com/mixxxdj/mixxx/issues/9283), who [want the release](https://github.com/mixxxdj/mixxx/issues/13286) | Release and Exit bring the track back by themselves |
| After the return, a wheel that still turned [pulled the track away again](https://github.com/mixxxdj/mixxx/issues/6930) | Reports of the wheel after the release, also as a nudge |
| Leaving a slip loop in the middle of a bar [sounds jerky](https://github.com/mixxxdj/mixxx/issues/15833). Open | Listen to it. In time isn't the same as musical |
| An older CDJ-2000NXS came back [2 to 3 beats off](https://forums.pioneerdj.com/hc/en-us/community/posts/204144235--SOLVED-CDJ2000-slip-mode-issue-on-first-initial-try) after a spin right after a search (people say, read by one of us) | Slip in the first second after a load or a jump |
| The nudge feels [floaty](https://github.com/mixxxdj/mixxx/issues/11091), and quick messages [replace each other](https://github.com/mixxxdj/mixxx/issues/11232) | The same turn, slow and fast, at several block sizes: the same distance |
| OpenDeck: a button set a loop and [ended it when it was let go](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/CHANGELOG.md#L316) | A double press within 20 ms |

## 7. Where our rules get in the way

| Rule | Problem |
|---|---|
| 10, 27, 28, 29, 45 | "The place that was heard" doesn't know about jumps. A press just after a beat jump has a `heard` from before it, so Pause would undo the jump, and Loop in would mark the old place. Halvings, nudges and slip returns must be remembered too |
| 22 | The new presses belong in it, or a jump meant for the old track moves the new one |
| 24, 37 | A playing deck can now go to a part that isn't decoded |
| 28 | "Never less than one beat" is for Loop out, not for halving and automatic loops |
| 30, 33, 38, 69 | All laps have one length, and they count from 0 again after a pause, another card or a hand. The straight place is lost then, so the ghost must be kept apart from the laps |
| 31 | The blend starts at the first possible frame, also just before a kick. Two quick jumps wait for each other's blend, so presses must add up first |
| 40, 41, 46 | The tempo stops at 16% and moves in straight lines. A nudge comes on top. During a blend, a nudge of 4% puts the start of the loop up to 0.4 ms off with a blend of 10 ms (calculated) |
| 49, 51 | After a jump that wasn't foreseen, the natural sound leaves its line for about 60 ms: 1.2 ms at 2%, 3.6 at 6% (calculated). Rare before, normal with beat jumps |
| 49, 52 | At 0%, the first nudge finds no grain machine ready. After it, every nudge is a sudden move |
| 57, 59 | With slip, the release doesn't glide back to the tempo: the ghost is already at full speed |
| 65 | A tempo move under the hand waits for the release. The ghost can't wait |
| 67, 69 | A loop that was halved under the hand can end at the release, although the owner never left it |

## 8. Still open

- **For someone with a CDJ:** where the sound goes when a loop is halved past its new end. Whether the 4 BEAT button takes the nearest beat or the one before. Whether the sound moves at once when a beat jump moves the loop: [one user](https://virtualdj.com/forums/261150/General_Discussion/Adjusting_Beat_Jump_Behavior_for_Loops_on_CDJ-3000_in_Virtual_DJ.html) of another program wanted it to play on. What Cue, a beat jump and Slip itself do while slip is in use. How far a quarter turn of the edge moves the track, and what a wheel does that still turns after a scratch.
- **For the owner:** Exit pressed again, back into the loop or not. An automatic loop and the cue point: neither program moves it. A jump before the start or past the end: nothing, or silence that keeps the beat. A loop that doesn't fit: nothing, or half of it. A jump under the hand. A beat jump during slip: move the ghost along, or come back to the old one.
- **For the ear:** the strength of the nudge, the blend of a slip return, and leaving a slip loop in the middle of a bar.
- **Not checked a second time:** the two threads of the Pioneer forum, which no longer let a program read them.
