# Scratching in Mixxx and OpenDeck

Sources: Mixxx [`1a41440`](https://github.com/mixxxdj/mixxx/tree/1a4144019433aff4faf1cf75f41de92ce0b79ee7) (C++, GPL-2.0-or-later) and OpenDeck [`38a68a0`](https://github.com/audiodestrukt/freedj-3000/tree/38a68a09ee287a26723c95d5d0adee05d4261b75) (Rust, GPL-2.0-or-later). Ideas only, in plain words.

Three models read: Opus 5.6 Mixxx, Astra 6.3 OpenDeck, Gemini Neon published methods and real wheels. Opus wrote this note from their drafts and checked in the source what they disagreed on. Nobody ran the programs or had a wheel. "Calculated" means a small calculation of our own, "by reading" a conclusion from the code. This note prepared step 4. What we chose afterwards is in [rules 55 to 70](../SPEC.md#exact-rules-the-hand-on-the-wheel).

## Summary

- **Take from Mixxx:** a hand that is counted from its touch, as a running total, so nothing drifts and a lost message repairs itself. Cue under the hand sets the cue point. A new track forgets the hand.
- **Take from OpenDeck:** reading the track directly in the sound card's thread. A volume that goes to 0 with the speed, near standstill. A window that closes lets go of the wheel.
- **Different from both:** every movement has its time, so the sound follows the *path* of the hand, a fixed moment later. No loop under the hand. A speed that never jumps at the release.
- **For chapter 7:** the wheel must send the time of its last count. That matters more than the method and more than the number of counts.

## 1. From the hand to the sound

- **Mixxx, mouse:** about every 16 ms it compares how far the hand and the sound have gone, and [makes a speed from the difference](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/positionscratchcontroller.cpp#L145-L327). In our model of it the sound trails the hand by 63 ms or more, and a scratch of 60 ms each way, 4 times a second, comes out at 16 to 35 ms.
- **Mixxx, controllers:** a filter [guesses the speed from the ticks](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/controllers/scripting/legacy/controllerscriptinterfacelegacy.cpp#L759-L808), and the engine reads the guess once in each block. Their own comparison on a real wheel found that this drifts and that the way with positions doesn't ([#14070](https://github.com/mixxxdj/mixxx/issues/14070)).
- **OpenDeck, jog:** the sound [runs after the last position](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1639-L1650), faster when it is further away, at most 8 times the speed. That means about 40 ms behind a steady hand (calculated). The hand moves in [steps of 20 ms](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/input.rs#L194-L200) of music.
- **OpenDeck, timecode record:** speed, [smoothed over 13.5 ms while it changes and 200 ms while it holds](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/timecode/src/vinyl.rs#L222-L232). Before that, the pitch wobbled by [4.5 cents](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/CHANGELOG.md#L416-L429) from block to block, and people heard it as a warble.
- **Both chase**, because they don't know *when* the hand was where. We do.

### A line through the positions, or a follower?

Our drafts disagreed. One wanted a smooth line exactly through the timed positions. The other wanted a follower: a point pulled towards the last known position, as fast as possible without overshoot ("critically damped"). We calculated both, with a steady hand at 1.03 times the speed, a scratch of 60 ms each way 4 times a second, and a hand that stops dead.

| | Trackpad: delay | Pitch wobble | Wheel: delay | Pitch wobble | Rests after a stop |
|---|---|---|---|---|---|
| Follower, after the last position | 11 ms | more than an octave | 6 ms | ±110 cents | 16 ms |
| Line exactly through the points | 21 ms | ±16 cents | 3 ms | ±530 cents | 2 ms |
| Line, averaged over a short time | 21 ms | ±8 cents | 6 ms | ±58 cents | 6 ms |
| Follower, after the line | 18 ms | ±8 cents | 7 ms | ±25 cents | 17 ms |
| Line, averaged, with the time of the last count | | | 6 ms | below 1 cent | 6 ms |

Trackpad: a report every 8 ms, up to 3 ms late, in steps of 0.05 ms of music. Wheel: every 1 ms, up to 0.5 ms late, 9,728 counts a turn. The delay includes that lateness. Averaged over 16 ms for the trackpad and 8 for the wheel. The follower trails by 5 ms. The last column is for the wheel, from the moment the hand stops.

- **What decides is the line.** The last position stands still between two reports and then jumps. A follower that chases it speeds up at each report and brakes until the next. Given the line, it is as good as the averaged line.
- **Exactly through the points is wrong too**, and that was our first idea. A position is rounded to a whole count. At 1 ms, that rounding is a big part of each movement, and the line makes a jumping speed of it.
- **Our call:** a straight line through the timed positions, averaged over a short fixed window. All movements get the same delay, slow or fast. After a stop it is *exactly* at rest after a known time, where the follower creeps. It depends only on the positions, so the block size can't change it. The follower on the same line stays our second try, if the owner's hand prefers it.
- **The follower's extra push** (adding the hand's speed to remove its delay) isn't free. It shot 1.3 to 1.8 ms of music past the place where the hand stopped, against 0 without it.
- **Trackpad now:** one report plus half the window is 16 ms, on top of the delay of any press. A first feel is all step 4 asks. Keep fractions of a point: with steps of 1 ms of music, the wobble grows from ±8 to ±160 cents.
- **A wheel with 1 ms reports later:** the same code with a window of 4 to 8 ms, so 3 to 5 ms.
- **The time of the last count.** Between two counts, nobody knows where the wheel is. At the moment of a count, it is known exactly. A wheel that sends "count 5,310, at this microsecond" loses the rounding altogether, even with 3,600 counts a turn: from ±180 cents to below 1. Traktor's S4 Mk3 sends its [own clock](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/res/controllers/Traktor-Kontrol-S4-MK3.js#L3104-L3130) with its total. Ours should do it for each count.

## 2. Slow, still, turning round

- **A still hand:** at speed 0, a deck repeats one number for ever, and a hand that trembles makes it click. Both projects let the volume follow the speed: [Mixxx](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginepregain.cpp#L123-L152) at all speeds, louder than the file above normal speed, [OpenDeck](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1748-L1756) only below 0.05 times. OpenDeck once set it per block, and [it clicked](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/CHANGELOG.md#L402-L405).
- **Our call:** **take** OpenDeck's range, calculated for each frame from the speed at that frame. So each turn is silent for an instant by itself, wherever it falls in a block. How early it starts is for the ear.
- **Turning round:** Mixxx turns in [the middle of a block](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/bufferscalers/enginebufferscalelinear.cpp#L135-L149). When the two speeds differ, that moves the sound away from the hand (by reading). Ours has nothing to do at a turn: the line turns.

## 3. Fast

- **Both leave false notes in.** They read [between two](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1651-L1660) or [four neighbours](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/dvs.rs#L256-L264), at any speed. At twice the speed, a cymbal at 15 kHz should become 30 kHz and vanish. It comes back at 14.1 kHz, on a card of 44.1 kHz.
- **Our call:** the filter of step 1, narrower as the speed grows, in both directions. Its cost grows with the speed, so there must be a highest one. I propose 8 for the full filter, and above that a fall to silence by 16. The *place* follows the hand at any speed.

## 4. Touch and release

- **Touch.** Mixxx's mouse can't tell "still" from "late", so it plays on for [40 ms or more](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/positionscratchcontroller.cpp#L236-L257). OpenDeck pauses the deck and [remembers to go on](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1590-L1611). By reading, its buttons then see a paused deck.
- **Our call:** the hand takes the track where it is at `at`. One draft wanted the place that was heard at `heard`. That would pull the sound back by the delay at each touch, and a hand only cares about how far it moves from there. For Pause it stays the other way (rule 10): there the sound stops, and nobody hears the way back.
- **Release, Mixxx:** above 2.5 times the speed it is a throw, and [runs out slowly](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/positionscratchcontroller.cpp#L160-L189). By reading, a throw backwards goes from about -1 to +1 in one block at its end. OpenDeck [goes on from the hand's place](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2410-L2435), also when its sound is still behind.
- **Our call:** no invented spin in the engine. A real wheel turns by itself and says so. (Later that day the owner asked for it on the trackpad. So the part that sends the reports has a disc with a weight now: rule 70a.) The speed goes from the hand's to the tempo, or to 0, in a fixed time and through 0 if needed. A CDJ-3000X has [a knob](https://gzhls.at/blob/ldb/1/d/1/e/4753b69cac3adbf61d9d8940be0d5df6ee0b.pdf) for both times, touch and release (pages 74 and 75), so they matter. We start with two fixed ones, and the owner tries them. Key lock comes back when its stretcher is ready (note 3).
- **For chapter 7:** if the hand has gone and the wheel still turns, does the track follow the wheel?
- **Buttons under the hand.** Play only changes what happens at the release. Cue sets the cue point at the place under the hand, and nothing on its release: Mixxx [does that](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/controls/cuecontrol.cpp#L1565-L1573), and its comment says that Pioneer does too. Tempo and key lock count from the release. A new track forgets the hand until the next touch. In Mixxx, a load under the hand once [froze the program](https://github.com/mixxxdj/mixxx/issues/15082).

## 5. Does a loop wrap under the hand?

- **They don't agree.** In Mixxx it wraps in both directions, and it took two fixes ([#13007](https://github.com/mixxxdj/mixxx/pull/13007), [#14379](https://github.com/mixxxdj/mixxx/pull/14379)). OpenDeck's jog [ends the loop](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L2780-L2790) as soon as the hand asks for a place outside. Its timecode record wraps [only forwards](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/dvs.rs#L265-L272).
- **The CDJ:** one draft found secondary reports that the scratch stays inside the loop. The [manual of the CDJ-3000X](https://gzhls.at/blob/ldb/1/d/1/e/4753b69cac3adbf61d9d8940be0d5df6ee0b.pdf) says nothing about it: only Exit is named as a way out (page 82). **The owner can settle it by trying it on a CDJ.**
- **For wrapping:** the loop can't be lost by accident. Mixxx's faults are no argument against it: they come from its control, which took a wrap for a movement. Ours calculates places, and could wrap safely.
- **Against wrapping:** a hand that pulls the first kick back wants to hear what is *before* it, as on a record. A wrap plays the end of the loop there. The blend of a jump is made for one direction and lasts longer than a fast hand needs to cross a short loop.
- **Our call:** no wrap under the hand. The loop is looked at once, at the release, and not at the first crossing: a scratch on the first kick crosses the start at every stroke, and would end the loop each time.
- **One change to the table of the SPEC.** It says that the loop ends if the hand left it. Dropping the first kick of a loop means letting go just *before* it. So: released before the start, the loop stays on and the track plays into it, as rule 34 already says for Cue. Released at the end or after it, the loop ends.
- If the owner's CDJ wraps and they like it, wrapping is a small change, because the place is calculated from the hand's path either way.

## 6. Late, double, lost

- **A running total** makes a double or lost message harmless. OpenDeck's app sends [differences](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L1612-L1641): one that comes twice moves twice.
- **A lost release:** OpenDeck's deck once [stayed stopped](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L3501-L3514) after the page changed under a finger. Mixxx [ends the scratch](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/controllers/scripting/legacy/controllerscriptinterfacelegacy.cpp#L58-L79) when a controller goes.
- **Our call:** each touch has a number, and its movements and its release carry it, so an old release can't end a new touch. The release carries the last total. While the hand is still, the sender says "still here" at a steady pace. When nothing comes, the track slows down to 0 and stays held. When a late movement comes, it glides to the right place. A closed window or an unplugged wheel is a release. A minute without moving is normal.

## 7. What `SPEC.md` should say

- **"At most 10 ms"** mixes two things. Better: the *delay* between hand and sound, in time, constant, on top of any press: at most one report plus half the window. Beside that path, the sound is at most 1 ms of music off during the scratch above. After a stop: the exact place. After 1,000 turns: no drift.
- **The position under the hand** can be before 0 or past the end. If it is cut there, a hand that goes 1 second too far and comes back ends 1 second wrong. Keep the real one inside. Cut it for the screen and at the release. The end of the track doesn't pause a deck under a hand.
- **Movements need their own way in.** 1,000 reports a second fill the room for 64 presses in 64 ms, and then Play or the release would be refused.
- **Missing:** the highest speed, the target for false notes above normal speed, the two times of touch and release, and the buttons under the hand.
- **Missing cases:** touch during a blend of a loop, two turns inside one block, a hand back on the wheel while the speed is still going to the tempo, movements with the same time, and a total that starts again from 0.

## Not checked

What a CDJ does with a loop under the hand, and with a wheel that still turns. How often the Mac really reports a trackpad, and how finely. How all this feels.
