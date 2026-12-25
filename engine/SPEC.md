# Building the sound engine

**We build one program that plays one track, as well as a CDJ or better, from Play to scratching. It is built in seven steps. Each step ends with something the owner can try and numbers that prove it works.**

This is the plan for the "We do" part of [chapter 2](../chapters/02-the-sound-engine/README.md). The lesson explains the ideas. [DECISIONS.md](../DECISIONS.md) says what was chosen and why. Where the engine stands today is in [STATE.md](../STATE.md).

## The steps

| Step | We build | The owner checks | Finished when |
|---|---|---|---|
| 0 | The interface, the test bench and the test tracks | Nothing yet | The bench catches four faults we put in on purpose: a click, a late kick, a wrong pitch and a slow block |
| 1 | Loading a track, Play, Pause and Cue | Their own track on their Mac | All tests of step 1 pass |
| 2 | Loops with quantize | A blind test: the same loops from our engine and from others, without names | The owner finds ours at least as good as the best one |
| 3 | Tempo and key lock | Whether kicks stay sharp from -8% to +8% | Tests pass, and the owner accepts the sound |
| 4 | Scratching | A first feel, with a trackpad | Tests pass. The real feel is judged in chapter 7, with a wheel |
| 5 | Halving and doubling a loop, automatic loop, beat jump, nudge with the wheel, and slip as the last one | Loops that get shorter before a drop, and lining up two kicks by hand | Tests pass, and the owner accepts the feel |
| 6 | Making it faster and lighter | 30 minutes of playing | The [performance audit](#performance-audit) is recorded and the [chapter 2 test](../ROADMAP.md) passes with no late block in 30 minutes |

The steps go in order. Each one has its own pull request, on top of the one before, and none is merged before the owner has tried it. On 2026-12-22 the owner asked for steps 2, 3 and 4 before trying step 1, and for step 5 right after, so they are built in a row.

## What it does

**In:** one stereo track, Play, Pause, Cue, loops, quantize, tempo, key lock, scratching. Step 5 adds loops of a chosen number of beats, halving and doubling, beat jump, nudge and slip.

**Out, for later:** sync, hot cues, reverse play, finding the beats and the musical key, reading a USB stick, the real screens, the mixer and its effects. The code must not block them, and must not contain them.

### How each control behaves

We follow the CDJ, because the owner already knows it.

| Control | Behaviour |
|---|---|
| Play | Starts at the current position. Pressed again, it pauses |
| Cue, while playing | Jumps back to the cue point and pauses there |
| Cue, paused away from the cue point | Moves the cue point here. With quantize on, to the nearest beat |
| Cue, held at the cue point | Plays while held. On release, goes back to the cue point and pauses. If Play is pressed while Cue is held, the track keeps playing after the release |
| Loop in | Marks the start of the loop, and moves the cue point there. With quantize on, to the nearest beat |
| Loop out | Marks the end and starts looping. With quantize on, the end goes to the nearest beat, and the loop is at least one beat long |
| Loop out, pressed late | The engine goes back by whole loop lengths. Pressed 60 ms after the end, it lands 60 ms after the start |
| Loop out, pressed early | The track plays on to the chosen end, then loops |
| Loop in, during a loop | Does nothing |
| Loop out with no start marked, or during a loop | Does nothing |
| Exit loop | The track plays on past the end of the loop, without a jump. It also forgets the start |
| Tempo | From -16% to +16%. Changing it never moves the position |
| Key lock | [Starts on each time the player starts](../DECISIONS.md#decided). Keeps the pitch when the tempo changes. Loading a track or changing sound cards keeps the button setting. Scratching bypasses it while a hand is on the wheel |
| Hand on the wheel | The sound follows the hand, forwards and backwards. A still hand is silent |
| Hand off the wheel | The track goes back to its tempo if it was playing, and stops if it was paused. If the hand let go after the end of the loop, the loop ends. Before its start, the track plays into it |
| Hand off the wheel with a hard push, on a trackpad | The disc goes on turning and slows down to the speed of the deck, like a record. How long depends on its weight, which can be off |
| Automatic loop | A loop of 4 beats, or another number, in one press. With quantize on, it starts on the nearest beat |
| Halve, Double | The loop gets shorter or longer. Its start never moves, and the beat goes on |
| Beat jump | The track jumps by a number of beats, forwards or backwards, and stays in time. A loop that is on moves along |
| Edge of the wheel, or two keys | A nudge: moves the track a little, to line up two kicks. With key lock on, the pitch stays |
| Slip | While it is on, a loop, a scratch or a pause leaves the track running in secret. At the end of it, the track is where it would have been |
| Before the start, after the end | Silence before the start. At the end, the track pauses |

**What the owner hears is the reference.** Sound leaves the speaker a little after the engine made it. A press must be placed at the sound that was heard at that moment, so every press carries its time, and the engine subtracts what was still waiting to be played.

### Exact rules: Play, Pause, Cue and loading

The table above says what the owner feels. These rules say exactly what the engine does, so that builders and test writers agree. A *track frame* counts pairs of numbers (left and right) from the start of the file. An *output frame* counts the pairs given to the sound card since the deck was made.

**When a press counts**

1. Each press carries two moments, as output frames: `heard`, what was leaving the speaker when the owner pressed, and `at`, when the press takes effect. `at` is `heard` plus a fixed delay, so every press waits the same time, wherever it falls in a block.
2. The fixed delay is the delay of the sound card, plus the biggest block it usually asks for, plus 1 ms for a thread that wakes up late. It is set by the card's first block, and then it stays: a delay that keeps changing would feel worse than a longer one. It grows when two bigger blocks come within a second, and it never shrinks until the card or its rate changes. The card's own delay is taken again only when it was off by more than 1 ms for a whole second. A new delay counts from the first press that comes when no other press is waiting, so the time between two presses never changes on the way. A press waits from the moment it is made until the engine makes the frame `at`, also while no block has seen it yet. After a sleep or a jump of the clock, presses are held until the clock is sure again, and a press made before the jump is placed with the clock from before it. A press that already has its `at` keeps it. A press that still arrives after its `at` takes effect at the next frame made, and is counted as late.
3. `heard` is at most 1 second before the press takes effect. An older one counts as that old. Presses take effect in the order they were made. An `at` before the one of the press before it counts as the same moment. Two presses at the same frame are both done, in order, before any sound is made.

**Starting and stopping**

4. **Start.** The track frame at the position sounds exactly 2 ms after `at`, at full strength. During those 2 ms the engine plays the 2 ms of track just before it, with the volume rising from 0. So a kick on the cue point keeps its attack, and starting in the middle of a note doesn't click. From there on, the output is exactly the file. In numbers: with `S` = 2 ms in output frames, output frame `at + k` is the track at `position - (S - k) × file rate / card rate`, times `rise(S)[k]`, and `at + S` is the position itself.
5. **Stop.** The engine reads on for 10 ms while the volume falls to 0. After that the output is exactly 0. In numbers: with `F` = 10 ms in output frames, output frame `at + k` is multiplied by `1 - rise(F)[k]`, and by 0 from `at + F`. A stop during the 2 ms of a start doesn't cut the rise short: the rise goes on and the two volumes are multiplied. (Falling from the volume reached so far would click at -33 dB. Multiplied, it is -114 dB.) A stop at the same frame as its start makes no sound. So two late presses that arrive together can make none.
6. A start never cuts a fall that is still going on: the two are added. The sum can go over full volume, and the engine doesn't limit it: the mixer will, and until then the sound card does. Any number of them can overlap, and a block in which 8 of them start still keeps the time target, on a card of 44.1 or 48 kHz. On a faster card the block is much shorter, and there one stop keeps it.
7. Both volumes follow one curve, `core::rise`. It adds nothing above 3 kHz louder than -90 dB on a low note at full volume.
8. **Edges of the file.** Before the first frame there is silence, and at the end the last frame is played as it is, without a fall. A file that starts or stops in the middle of a note clicks there. That click is in the file, and we keep the file exact.

**Position**

9. Paused positions and cue points are whole track frames. "At the cue point" means less than half a frame away.
10. **Pause** puts the position at the track frame that was heard at `heard`, to the nearest whole frame (the later one when it is exactly between two), and never past the last one. If that moment is before the starting point was heard (the last start plus 2 ms), the position is the starting point.
11. During the 2 ms of a start, the position the engine reports is the starting point.
12. At the end of the track the deck pauses by itself. The position is the length of the track.

**Play**

13. Paused: starts from the position. Playing: pauses. At the end, or without a track: does nothing. A paused deck at the end of the track with a loop on, whose end is there or later, is not at the end: it starts, and rule 33 puts it into the loop. One case in between: the track has just ended, but the owner was still hearing it when they pressed (`heard` is before the moment the end was heard). They meant to pause, so the deck pauses where they heard it, as in rule 10. The end was heard when the position reached it, also when the length becomes known only later, after a hole (rule 24).
14. While Cue is held and the track sounds: the track goes on with no change at all in the sound, and releasing Cue does nothing any more. From then on it is playing like after any Play, and the next Play pauses. The order decides, even at the same frame: Cue then Play goes on after the release, Play then release goes on, and release then Play stops, goes back to the cue point and starts again from there.

**Cue**

15. Playing: stops, and the position goes to the cue point. Nothing more happens while it is held or when it is released.
16. Paused at the cue point: starts, as long as it is held. Releasing it stops, and the position goes back to the cue point. If the track ends in between, the deck is paused at the end and Play does nothing, but the release still goes back to the cue point.
17. Paused elsewhere: the cue point comes here, and the position is the cue point. No sound, and nothing on release.
18. With quantize on, rule 17 takes the nearest beat, if it is at most half a beat away and before the end of the track. Exactly between two beats, the earlier one. Before the first beat of the list, half a beat is half the first gap, and after the last beat half the last gap. If no beat is that close, or there are fewer than two beats, the cue point comes exactly here. Only beats before the end of the track count, also for the gaps and for the two beats. A beat less than a thousandth of a frame before the end is at the end. The beat is rounded to a whole frame, and never past the last one.
19. Paused at the end of the track: the position goes to the cue point. No sound. This rule comes before 16 and 17, also on a track without a single frame.
20. A second press while Cue plays the track is ignored. In any other state it counts as a new press. A release that doesn't end rule 16 is ignored.

**Loading**

21. The old track falls as in rule 5. The new one is there at once: paused, position 0, cue point 0. Quantize stays as it was. A held Cue is forgotten.
22. If a track was playing, or held by Cue (also after its end), when the new one came, Play and Cue presses made while the owner still heard the old one (`heard` before the frame where that load took effect) are ignored. They were not meant for the new one. A release is never ignored, or a held Cue could play for ever. More loads right after it don't move that moment, because they interrupt nothing the owner could hear.
22a. **Whether a deck is free.** The state alone doesn't say it: a Play or a Cue can still be on its way, and then the old track is heard for a moment although a new one was put on a deck that stood still. Usually that takes some milliseconds. After one very long block, or before the first one, it takes as long as that. So nobody guesses the time: `deck-live` counts the presses, and its report says how many of them the deck has done (`Report::done`), and whether one that can start it is still waiting (`Report::starts`). A press is done when the frame at which it took effect was made, wherever it waited before: with the window, in the queue, refused by the deck (rule 23), for its frame, or for the disc (rule 70a). When the sound card changes, what the deck holds is done at once (rule 26), and what is still in the queue isn't. The count and the state in one report are of the same moment. A deck is free (`Report::is_free`) when no start waits, and neither its state nor the one that is heard is playing. Then nothing of its track is heard any more without another press, except for the last fall of a stop. A hand can still move it.
23. The engine never frees a track. It gives it back, once its last fall is over. It keeps the place for that from the moment it accepts a load, so an accepted load always happens. Without a free place it refuses the load, and the presses behind it wait.
23a. **New beats** for the track that is on the deck (`Press::Beats`) take effect at their `at`, also while it plays. Nothing that is heard changes, and nothing that the deck shows: the place, the cue point, the marked start with its fraction, the loop with its length, its number of beats and its laps, and slip with its ghost, all stay as they are, to the frame. From then on each press uses the new beats, also one whose `heard` is earlier. A press or a release that is already under way goes on as it began. One thing uses the new beats without a press, also with quantize off: with key lock, a later jump of a loop looks for the next beat (rule 82). The place on the deck stays the same, but the natural sound can meet it at another frame. The engine never frees the old beats: it gives them back in the same way as a track, and also keeps the place for that. Old beats have no fall, so they come back at once, also before an older track that still falls. The beats go to the track that is on the deck at `at`, whatever `heard` says, and the sender makes sure that they belong to it. Without a track, the press does nothing, and the new beats come back at once.
23b. **Who frees the memory of a track.** An hour of sound is about 1.3 GB in many pieces, and to free them took 1.7 ms on the server, much longer on a small computer or with memory that is locked. Several parts hold a track, and nobody knows who is the last to let go of it: the window, the buttons, or whoever reads the file. So nobody frees it there. From the moment a track goes to a deck (`Remote::press`), the last one only hands its memory over, and a thread of `deck-live` frees it (`Track::freed_by`).
24. A track can play before it is fully decoded. When the decoded part is about to run out, the engine falls to silence over its last 10 ms. At another rate, the engine also needs some numbers after each place to calculate it, so the fall is over that much earlier. The position goes on. The sound comes back with a rise of 2 ms, during which the position goes on too: every frame sounds where it would have without the hole, so the beat stays in time. It comes back as soon as 50 ms are decoded ahead of the position, or the whole rest of the track. A fall that has begun is always finished first. When a press leaves less room than its own fall needs, before the decoded part runs out, the fall is cut short and can click. That is only possible in the first seconds after a load. A start is different: it waits for the same 50 ms with the position at the starting point, so the first kick is never lost. The deck already says that it plays, and Pause during the wait goes back to the starting point. Each output frame that is silent because of this rule is counted as missing, and stays counted. What is decoded is looked at once in each block, so this rule is the one place where the sound depends on the blocks. When the real length becomes known, a position past it becomes the end of the track, and a cue point at the end or past it becomes 0: there is nothing left to play from there.
25. When the file and the sound card have different rates, the engine reads the file in steps of file rate / card rate. The places are exact: after 3 hours they are still less than one frame off.
26. When the sound card changes, or its rate, everything stays where it was. A new card with the same rate counts too. Presses still waiting take effect first, in order and without sound. Then a track that is playing, or held by Cue, goes on from its position with a new start (rule 4), to the nearest whole frame as in rule 10, and falls that were going on are dropped, because the old card is already silent. The few milliseconds that the old card hadn't played yet are skipped.
26a. **When a card keeps the engine**, because it broke, a new one takes its place (`Engine::take_over`). It gets the track and what the old one said after its last block (`Status`), and goes on as in rule 26. The presses that the old one hadn't done (`Report::done`) are pressed again. Three things aren't in a `Status`. The fraction that a loop carries from lap to lap begins at 0 again (rule 77). The sound that still fell is gone, as in rule 26. And a ghost of slip in a loop doesn't say whether that loop was turned on in slip: while the deck plays, it was, and on a paused deck it was if the ghost is outside the loop. Nor does it say where in that loop Play would start: when the size of the loop was changed before the pause, Play can start in another part of it. A deck that a hand led away from its ghost goes on at the ghost.

### Exact rules: loops

*Start* is where a loop begins, a whole track frame. *Length* can have a fraction, because beats rarely fall on a whole frame. *End* is start plus length. The *straight place* is where the track would be if the loop had never jumped.

**Pressing**

27. **Loop in** marks the start at the place that was heard: when the track sounds, the position of rule 10, and when it is paused, the position. With quantize on, the start is the beat of rule 18. If there is none, it is the place itself. The cue point goes to the same whole frame, and when paused, the position too. The sound doesn't change. A second Loop in replaces the first. It does nothing while a loop is on, without a track, or paused at the end of the track.
28. **Loop out** turns the loop on. It does nothing without a marked start, or while a loop is on.
    - Without quantize, or with fewer than two beats in the list, the end is the place that was heard, as in rule 27, and the length is the end minus the start.
    - With quantize on and at least two beats in the list, the length is a whole number of beats, at least one: the number that brings the end nearest to the place that was heard, and the smaller one when that is exactly between two, to a thousandth of a frame. So the loop keeps the beat, also when its start isn't on one: the first frame of a track, or a start marked before quantize was turned on. Beats are counted along the list, and a place between two of them is a fraction of that gap. Before the first beat the list goes on with its first gap, and after the last one with its last gap. Here a beat on the very end of the track is part of the list too.
    - A start or an end that came from a beat counts with its fraction, also when the cue point was rounded.
    - When the length of the track is known, a loop in whole beats never ends more than one frame after it: it takes the biggest number of beats that fits. If not even one fits, nothing happens, and the start stays marked.
    - Any other end more than one frame after the end of the track moves to it. Up to one frame later it stays, because only the start was rounded, and a loop to a beat at the very end of the track must keep its length. The old lap is silent there.
    - If less than 10 ms of the file is left after all that, nothing happens, and the start stays marked.
    - It works on a paused deck too, without a sound, and that is also what a press finds that arrives just after the track has ended. On one that has reached the end with Cue still held (rule 16), Play does nothing before the release, here too.
    - It cancels a way back of rule 29 that has not begun. What was heard since that jump still counts as places on the old lap, because the new loop was marked there.
29. **Exit** turns the loop off and forgets the start, so a Loop out by mistake, two minutes later, can't throw the track back. The track plays on past the end. If a jump had begun before the press took effect, and the lap that was heard at `heard` was an earlier one, the engine goes back to that lap as soon as the current blend is over. This blend lasts `LOOP_SHORT_MS`, or half the loop that was left if that is shorter, whatever length is set, because the kick after the loop may already have begun. One case doesn't wait: the current blend is the one that leaves the lap that was heard, or the sound that it leaves is already at the place where the Exit goes back to, for example after a beat jump at the same frame. Then the way back begins with the press, as a second blend that multiplies the first: with `n1` and `n2` the volumes of the new lap in the first and of the old one in the second, the new lap sounds with `n1 × (1 - n2)` and the old one with the rest. It ends where the first one ends, but lasts at least `LOOP_SHORT_MS`. So the kick on the beat after the loop is whole, also when Exit comes just before it. Only in the last `LOOP_SHORT_MS` does it lose a little of its first moment, at most 1.5 dB: a faster way back would click. When the Exit takes effect after the jump, the kick has already begun, so it loses that part too, unless the loop begins with a kick itself: 1.6 dB when it is 3.5 ms late. The track goes on from what the owner was hearing. For every later press, what was heard since the jump counts as places on that lap too. So a Loop in right after such an Exit marks the beat that the owner hears as the next one, and not the start of the old loop. If that lap is past the end of the track by then, the deck pauses at the end at once (rule 12), before any other press at that frame, and the lap that played still falls as in a blend. Without a loop, Exit only forgets the start. An Exit and a stop at the same output frame count in their order.

**Playing**

30. **Laps.** Lap 0 is what plays when the loop is turned on. Lap `k` plays the straight place minus `O(k)`, the whole number of track frames nearest to `k × length` (the higher one when it is exactly between two). It begins when the straight place reaches `start + O(k)`. So every lap begins exactly on the start, two laps differ by one frame at most, and the loop never drifts. The fraction that is left when the loop ends is dropped. That is at most half a frame, 0.01 ms for each loop. (Since step 5 it is carried on instead: rule 77.)
31. **The jump** is a blend: the old lap goes on and falls, the new one rises, with the two volumes of `core::blend_at`. It lasts the *blend length*, or half the loop if that is shorter, rounded down to whole output frames. The blend length is `LOOP_MS`, 10 ms, unless `Deck::set_loop_blend` has said another one, from `LOOP_SHORT_MS` to `LOOP_LONG_MS`, 5 to 40 ms. A new length counts for each blend that hasn't begun yet. The way back of rule 29 has its own. It ends at the jump. In numbers: with `J` the first output frame where the next lap begins, and `B` the output frames of the blend, both sound from `J - B` to `J - 1`, and from `J` on only the new one. So the first kick of the loop is whole. When `J - B` is already past (Loop out took effect late), or another blend is still going on, the blend starts at the first frame it can. If `J` is still ahead, the blend is shorter and ends at `J`, so the first kick is whole here too. But it lasts at least `LOOP_SHORT_MS` (rounded down to whole output frames too), so with less than that left, the kick loses a little of its first moment, less than 1 dB. At `J` or after it, the blend lasts `B` frames, or less when the old lap runs out of decoded file before that: then it ends there, if that leaves at least `LOOP_SHORT_MS`. The new lap is the last one that has begun at that frame, and at least the one after the old lap. So a Loop out pressed 60 ms after the end lands 60 ms after the start, plus the wait of the press.
32. **Position.** During a blend, the position is the one of the new lap, unless that is still before the start of the loop. Then it is the one of the old lap. So in a loop, the position goes from the end to the start at the frame `J`. When a slower tempo moves `J` to after the end of the blend, the position still goes over at `J`, and an Exit goes by that too.
33. **Pause** follows rule 10, and the loop stays on. If the position is at the first frame of the next lap (`start + O(1)`) or after it, it goes back to the last lap that has begun there: minus the biggest `O(k)` that doesn't take it before the start. Loop out on a paused deck does the same. If that is still the first frame of the next lap, because two laps can differ by one frame, it is the start. When the loop ends with the track, that is its start too. When the track goes on a little after the loop, it is as far after the start as the track was after the end. Play then goes on in the loop, and its laps count from 0 again, from the new starting point.
34. **Cue** follows its own rules. Each time the position goes to the cue point, the loop stays on if the cue point is more than one frame before the first frame of the next lap (`start + O(1)`). If not, the loop is off and its start is forgotten. (One frame, because the start, the end and the cue point are each rounded: the beat that ends the loop must always count as its end.) One case is different: a Cue with quantize on, on a deck that is paused inside the loop, when the nearest beat is that far or further. The end of a loop is the same moment as its start, so the cue point goes to the start, and the loop stays on. A beat at the end of the track, up to one frame after it, counts here too. A cue point before the start plays into the loop.
35. **Starts and stops.** The 2 ms of a start and the 10 ms of a stop multiply whatever sounds, both laps of a blend included. A blend that has begun goes on during a stop, and no new one begins.

**Edges**

36. The end of the track doesn't pause the deck when the loop ends there: it jumps. Before frame 0 there is silence, also for a blend.
37. In a loop, only what will be played has to be decoded (rule 24): when the end of the loop is decoded, with the few numbers that the rate converter needs after it, nothing runs out. At another tempo or with key lock, one sound can come further than the loop: a natural one ahead of the line, a machine that looks ahead, or an old lap that goes on longer after a move. That sound leaves before it reads past the decoded part, in a blend of at most 10 ms, and the lap of the position takes its place. While the sound is away because of rule 24, laps go on at the same moments. It comes back with the lap that has begun by then, alone: an old lap that was silent takes no part in a blend. When a blend is going on at that moment, it is the new lap, also before the jump `J`, and the position still goes over at `J`. So a Loop out in such a hole brings the sound back once, with one rise. A blend that lost its old lap in this way still ends when it would have, for the next jump and for an Exit. When the real length becomes known, a loop that ends more than one frame after it ends there, and is off if less than 10 ms of the file is left. A blend that has begun goes on as it was planned. After it, the laps count from 0 again, and an Exit doesn't go back to a lap from before. If it stays on, a paused deck that was at the end or past it goes back into the loop as in rule 33. A marked start at the end or past it is forgotten.
38. When the sound card changes (rule 26), the loop stays on, its laps count from 0 again, and a blend that was going on is dropped. If a way back still waits (rule 29), the track goes on from where it leads.
39. A new track forgets the loop and the marked start. Rule 22 holds for Loop in, Loop out and Exit too. Switching quantize never moves a loop that is on.

### Exact rules: tempo and key lock

*Tempo* is what the owner sets, from -16% to +16%. *Speed* is how fast the track moves now: 1 at a tempo of 0%, 1.04 at +4%. The *line* of a sound is its place in the track at each output frame.

**Tempo**

40. **A move** is a press with its own time. A tempo outside the limits becomes the nearest limit, and one that isn't a number does nothing. Presses at the same output frame count in their order, and two moves there are one: the last, also with a Play or a Pause between them. A new track, a pause and another sound card leave the tempo as it is.
41. **While the deck plays,** the speed goes from what it is to the new one in a straight line over 10 ms, from `at` on. A move during that line starts a new one from the speed reached. The position never jumps. In numbers: with `R` = 10 ms in output frames, `a` the speed at the output frame `at` and `b` the new one, the position at `at + k` is the position at `at`, plus `(a × k + (b - a) × k² / 2R) × file rate / card rate`, for `k` up to `R`. From there on it goes on at `b`.
42. **When nothing moves yet** (paused, or a start that waits for the decoder), the new speed counts at once. During the 2 ms of a start, a move waits until they are over, and then the last one counts. If the deck stops before that, the move counts at once, as when paused. So the starting point always sounds exactly 2 ms after `at`, and rule 4 holds with each step multiplied by the speed.
43. **A sound that falls keeps its line.** That goes for the fall of a stop and for the one of rule 24. Moves made after it began don't touch it.
44. **Back at 0%** the position keeps its fraction of a frame, and the engine goes on calculating between two numbers. The output is exactly the file again from the next start on a whole frame.
45. **What was heard** (rules 10, 13, 27, 28 and 29) counts the moves of the last second. The engine remembers them, because they can't be calculated back.
46. **Loops.** The straight place moves at the speed too. While the tempo moves, nobody knows exactly when the next lap begins. So a blend begins at the first output frame from which the next lap is as near as the blend is long, on the line known at that frame. Then it lasts its whole length, whatever the tempo does. If a move brings the next lap nearer than a whole blend, rule 31 decides as for a late Loop out. The shortest loop, 10 ms, and the half of a short loop in rule 31 are counted in the track, at normal speed.
47. **Reading faster than the file's own rate** can turn high notes into false ones. The filter follows the speed, not only the two rates. Two filters let the highest notes through at slightly different volumes. So where one takes over from another, they fade into each other over 0.5% of the speed. At 0% there is always one filter alone.

**Key lock**

48. **Key lock keeps the pitch that the track was recorded with.** It changes only the sound. The position, the laps, the cue point and the moments of all presses are the same with it and without it, to the last number. An engine that was made without a grain machine remembers the button and shows it, and reads directly.
49. **Three ways of reading.** *Direct*: along the line, so the pitch follows the speed. *Natural*: at normal speed from the place where it began, so the pitch is right, and the place slowly leaves the line. *Stretched*: along the line, at the right pitch, by the grain machine of `core::Stretch`. Without key lock the deck reads directly. With key lock on:
    - A start is natural. If the tempo is 0%, it stays so, and the output is exactly the file.
    - If the tempo isn't 0%, or as soon as it leaves 0%, a grain machine gets ready, a little in each block. That takes the same time at each start, at most 60 ms, counted from the start or the press to the first frame of the blend. Then the sound goes from natural to stretched in a blend of 10 ms.
    - So the first kick is the track itself, and Play is as quick as without key lock. The price: at +6%, the natural sound is 3 ms from its line after 50 ms, and the blend takes that back. The jump of a loop takes it back too: the new lap is exactly on the line where its blend ends.
    - Once stretched, it stays so until the next start, also when the tempo comes back to 0%. A slider that crosses 0% makes no blend.
50. **Switched on while playing:** if the tempo is 0% and always was since the start, nothing changes. If not, the deck goes on reading directly while the machine gets ready, then it blends. **Switched off:** a blend of 10 ms to direct reading, from `at` on. If the machine wasn't ready yet, the deck stops preparing it, and goes to direct reading in the same way.
51. **Loops are joined before the stretching.** The machine gets the track with its laps already blended, so it never notices the jump. A press can change a jump that the grains already contain: a Loop out shortly before the end, an Exit, or the way back of rule 29. Nothing changes at the press itself then. The old stretched sound goes on along its old laps, and the blend comes where rule 31 or 29 puts it, at the same frames as without key lock. It goes from the old sound to a new natural one, on the right lap, that is exactly on the line at the frame where the blend ends, or at the next beat (rule 82). So the first kick of a loop is whole and on the beat, also after a late Loop out. The natural sound becomes stretched as after a start. When the laps change while a machine gets ready, it begins again, and it is still ready at the same moment if enough time is left. An Exit that cancels a jump works the same way, at the frames where that jump would have been. When Exit turns back during such a blend, the old sound is the lap that was heard, so the machine goes on with it, and only the natural one leaves again. A stop is the one press that doesn't change such a jump: when the grains already contain it, it goes on under the fall of rule 5, though rule 35 lets no new blend begin there. *Known limit:* a lap shorter than 50 ms is about as short as the window of the machine, and sounds more like a tone than a rhythm. The machine keeps tones, so such laps keep the repetition that they have at 0%, and can be off the beat by half a lap, up to 15 ms. That is so for loops of 1/16 and 1/32, and for a few laps of 1/8 above 150 BPM. Longer laps keep the rhythm within 1 ms, also when they were halved from a longer loop. After Double or Exit, the next kick is on the beat again.
52. **Grains** are made at output frames that the start decides, so nothing depends on the blocks. A grain uses the line and the loop as they are known when it is made. After a sudden move the kicks can be off by a few milliseconds for the length of one grain, and then the next one puts it right. That also goes for a move while the machine gets ready: once the blend is over, the sound is on its line. A machine can ask for a few grains only to hear the sound before the start (`run_up`). These lie two hops apart at any speed. With less of that sound, a nudge that slows the track while a machine gets ready clicks.
53. **Decoding.** The machine looks ahead in the track, so rule 24 counts what it needs on top. That is a fixed number of frames for a machine and two rates, and never depends on the blocks. When the sound comes back, it comes back as after a start, at the place that belongs to its first frame, also at 0%.
54. **Stops, and the end of the track.** A stretched sound falls as in rule 5, and here also at the end of the track: the sound goes on for 10 ms, with silence after the last frame of the track, while its volume falls.

### Exact rules: the hand on the wheel

A *report* says where the hand is: the number of its touch, its moment, how far the hand has gone since it touched, and if it has let go. The way is counted in seconds of music at normal speed, forwards or backwards. It is a total and never a difference, so a report that is lost or comes twice does no harm.

**From the hand to the sound**

55. **Reports have their own way in,** next to the presses: 1,000 of them can wait. Each has its `at`, with the same delay as a press (rule 2). That delay doesn't change while a hand is on. At the same frame, presses are done first. Under a hand many presses mean something else, so `deck-live` never gives a press the frame of a touch or a release that was made before it: the press gets the next frame, also when both come late. Of two reports with the same `at`, the last one counts, and an `at` before the one of the report before it counts as the same moment.
56. **The path of the hand** is a line through its reports, as a function of time. Between two reports that are at most `gap` apart, it is straight. If they are further apart, the hand is taken as still until `gap` before the second one. The ways of all touches add up in one path, and between two touches it is flat. If the first report of a touch is lost, the next one goes straight to its total in the last `gap`.
57. **The sound follows the average of that path** over a short time, `smooth`, that ended `gap` ago. The middle of that time counts most: at `x`, from 0 to 1 along `smooth`, the weight is `30 x² (1 - x)²`. So each change of the hand's speed becomes the curve of `core::soft`, without a corner. (With the same weight everywhere, a trackpad clicks at -46 dB. Like this, ordinary scratches stay below -80 dB.) The hand is always heard the same time later, `gap` plus half of `smooth`, whether it is slow or fast. It never overshoots. When the hand stops, the sound is exactly at rest after `gap` plus `smooth`. **A hand that lets go while it moves** doesn't stop at once. The last `gap` before a release is always one straight line, from where the path was at its beginning to the place in the release, whatever was reported in between. So a release that repeats the last place still has the speed of the hand. From the release on, that speed goes to 0 over `REST_MS` = 20 ms (over `smooth`, if that is longer) instead of `smooth`, along the same curve, on every device. So the track goes a little further, like a record that is let go. A hand that was still for `gap` before the release changes nothing. All this needs a report of the same touch before the release. Without one, or with a touch at the same frame as its release, the release counts with its place only. A release less than one `gap` before another one loses its own glide, because the line of the second one takes its place. Both numbers belong to the device (`core::Wheel`): 17 and 14 ms for a trackpad, which reports every 8 to 16.7 ms, and 1.5 and 6 ms for a wheel that does it every 1 ms.
57a. **Two wheels.** The deck has one set of `gap` and `smooth`, and another device brings its own (`Deck::set_wheel`). They count from the first frame at which no hand is on and the path rests, or from the next touch, if that comes earlier. Then the path of the hand before it goes on alone to its rest, with its own numbers, and the new touch begins with the new ones. The place is the sum of both, so nothing jumps and no way is lost. A release while the first one still moves counts with `REST_MS`, as after a glide (rule 59). One thing is left: a trackpad is heard about 15 ms later than a wheel, so a tap on the wheel right after a hand that moved on the trackpad at the speed of the deck can bring the track to 1.95 times its speed for those 15 ms. With the old numbers under the new hand, the record went by jerks: a trackpad that reports every 16 ms, taken as a wheel that does it every 1 ms, stood still for 14.5 ms and then made the whole way in 1.5 ms. A third device that comes while the first one still goes to its rest waits until the second one has come to its own rest, or for the next touch after the first one rests. So does one that comes after a hand with more than 2,048 reports in its last `gap` plus `smooth`: that takes over 20 of them each ms. A path that is copied in the middle of all this takes both hands along: the one of the ghost (rule 88), and the one of a sound that falls (rule 91).
58. **The place** is always one sum: where the track was, plus what the deck has played by itself, plus the averaged path. So nothing chases anything, and no error can add up.

**Touch and release**

59. **Touch.** From `at` on, the deck's own speed goes to 0 over `TOUCH_MS`, along `core::soft`: with `T` = `TOUCH_MS` in output frames, it is multiplied by `1 - soft(k / T)` at the output frame `at + k`. The sound carries on from the place of that moment, and doesn't go back to what was heard. During a move of the tempo, the speed reached counts, and the rest of the move waits for the release. **Release.** From `at` on, if the deck plays, its own speed goes from 0 to the tempo over `RELEASE_MS`, along the same curve. The path comes to rest by itself, as in rule 57. **A hand that still moves** when it lets go would add its speed to that of the deck, and the track would jump up in pitch. So the deck's own speed comes back in two parts. Let `w` be the speed of the averaged path at `at + gap`, as a part of the deck's own speed, forwards or backwards, and at most 1. All of that is known at `at`. The part `1 - w` comes back as above. The part `w` comes back while the hand's speed goes: from `at + gap` on, over the same time and along the same curve as in rule 57. So a still hand lets go at once, a hand at the speed of the deck lets go without any change, and the speed never goes past both of them. A hand that lets go without having moved, while the glide of an earlier hand still goes on, counts with `REST_MS`. One small jump is left: a hand that goes along with the music and stops for 5 to 20 ms before it lets go can still bring the track to 1.35 times its speed, for about 10 ms. If a hand comes back before the second part is there, the touch multiplies that part too, so it goes away with the rest. The release is over when both parts are. Play on a paused deck whose path still glides counts as for a still hand: nobody can press that fast. **Both together.** If one comes before the other is over, both go on, and their changes add up. So the speed never has a corner. Both times are the same, so a touch without a movement makes the track late by exactly the time that the hand was there, however short that was.
60. **A release belongs to its touch.** One with an older number is ignored. One with a higher number whose touch was lost still counts with its way. A higher number while the hand is still on ends the touch before it. If no report comes, the hand is still: a minute like that is normal. Whoever sends the reports must send a release when the window closes or the wheel is unplugged.
61. **Volume.** It is a function of the speed at each output frame, `core::hand_volume`: 0 at a standstill, 1 from 0.6 times the normal speed on, and from 8 times on it falls, to 0 at 16 times. So a still hand is silent, each turn of the hand passes through silence, and nothing clicks. There is no rise of 2 ms and no fall of 10 ms under the hand. The place follows the hand at any speed.
62. **False notes.** The filter of rule 47 follows the speed up to 12 times, forwards and backwards. Above 8 times the volume falls (rule 61), so what comes back wrong there is quiet too.
63. **Edges.** Under the hand, the place can be before frame 0 or past the end. There it is silent, the deck doesn't pause, and the real place is kept, so a hand that goes too far and comes back is right again. The position that the deck reports is cut to the track. After the release, a playing deck that is before frame 0 plays silence until the track begins, and one at the end or past it pauses (rule 12). A paused one that is before frame 0 goes to frame 0, and one past the end stands at the end, like a track that has ended: Cue goes back to the cue point then (rule 19).
64. **Not decoded yet** is silent under the hand. The volume falls before it along `core::soft`, over the last 10 ms of the track, or over 10 ms times the speed when the hand is faster than normal speed. (Between 0.75 and 1.25 times, that length goes over from one to the other without a corner, and may be up to 4% longer.) It is 0 at the last place that the filter can still calculate. When the track arrives, the sound rises over 2 ms. In the middle of that fall, it rises from the volume that it has, which goes on with its change meanwhile, or the corner would click. With `g` that volume, calculated as in rule 68 but without the fall of rule 5, frame `k` of the rise has the volume `g + (1 - g) × rise(S)[k]`. The same holds when the hand lets go there: the volume goes on from where it is. The frames count as missing (rule 24).

**Buttons under the hand**

65. **Play** changes only what happens at the release. **Pause** doesn't move the position, not even as in rule 10. **Tempo and key lock** count from the release. A move of the tempo during a release waits until both of its parts are over (rule 59), and then the last one counts, in the straight line of rule 41. A touch and its release at the same output frame, with a path that doesn't move, are no hand: `Status::hand` is false at once, and a move of the tempo doesn't wait.
66. **Cue** sets the cue point at the place that was heard, as in rules 17 and 18. The track stays under the hand, nothing starts, and its release does nothing. If Cue was already held when the hand came (rule 16), its release makes the deck paused, and the track stays under the hand.
67. **Loop in, Loop out and Exit** follow rules 27 to 29 with the place that was heard, and never move the track under the hand. On a paused deck that still glides after a release, Loop in marks the place and the glide goes on.
68. **A new track** forgets the hand until the next touch. The old sound falls as in rule 5, at the speed it had. Its volume was changing under the hand (rules 61 and 64), so it goes on with that change, and the change itself goes to 0. With `v` the volume at the first frame of the fall and `c` how much that is more than at the frame before, it is `v + c × L × (x - x³ + x⁴ / 2)`, times the fall of rule 5. `x` goes from 0 to 1 over the `L` frames of the fall. If the volume would pass 0 or 1, `L` is shorter: twice the way to there, divided by the size of `c`. This holds for every stop under a hand, also during the glide after a release. When the sound card changes (rule 26), the hand stays on, and the presses and reports still waiting take effect first, in the order of their `at` (rule 55).

**Loops and key lock**

69. **No laps under the hand.** The hand moves through the whole track, so it can pull back the first kick of a loop and hear what is before it. A blend that had begun goes on, and both laps follow the hand. A way back that still waits for another blend (rule 29) has not begun, so the touch drops it: the track stays on the lap that the hand took, and what was heard counts as it was. If its turn comes at the very frame of the touch, it begins. The loop is looked at once, at the release, with the place that the hand has reached when it lets go, also the part of its way that isn't heard yet: before the end of the loop it stays on, also before its start, and the track then plays into it. At the end or past it, the loop is off and its start is forgotten. The laps count from 0 again. No blend begins before the path is at rest and the release is over. That goes for the blends of a lap. A jump of rule 72 does begin its blend in that time, for example a beat jump. A new size (rule 76) counts at once in that time, also for `Status::looping`, but the track goes back by whole laps only when it no longer follows the hand.
70. **Key lock is off under the hand.** At the touch, a stretched sound goes over to direct reading in a blend of 10 ms, both on the same place. After the release, once the track no longer follows the hand (`Status::hand`), a grain machine gets ready while the deck reads directly. Then it blends, as in rule 50.

**A disc that goes on turning**

70a. **For a trackpad and a mouse only.** A real wheel goes on turning after a push, and its reports say so. A finger that leaves a trackpad says nothing more. So `deck-live` can keep a disc of its own, with a weight: when the hand lets go fast enough, it goes on sending reports for the same touch, as a wheel would, and the engine never knows the difference.
    - *The speed at the end:* `a` is the average speed over the last 20 ms up to the last movement, and `b` the one over the 20 ms before that. The finger leaves `rest` ms after its last movement, and until then it goes on slowing down as before. So the speed is `a + (a - b) × (10 + rest) / 20`, and a finger that slows down counts with what it has left. It is 0 if that points the other way than `a`, and never further from 0 than `a`. After 25 ms without a movement, the hand stands still and pushes nothing. Between two movements the finger went in a straight line, and if they are more than 17 ms apart, it stood still before that, as in rule 56.
    - *Fast enough:* that speed is at least `PUSH` = 1.5 times normal speed away from the speed that the deck would have without a hand, and also at least 1.5 away from standing still. The speed of the deck is 1 plus the tempo if it plays, and 0 if it is paused. Otherwise the release goes out at once, as before. So a slow pull back on a deck that plays is a plain release. A finger that turns round and leaves before the trackpad has reported the way back still pushes forwards: nobody can see that it turned.
    - *The way back:* the speed of the disc goes in a straight line to the speed of the deck, by the same amount in each millisecond, as with friction. It starts from at most 12 times normal speed. When it gets there, it keeps that speed for one `gap`, because the deck takes the last `gap` before a release as one straight line. Then the release goes out, and rule 59 makes it without a change.
    - The weight says how much that is: a push that is 5 away from the deck's speed takes 0.4 s with a light disc, 1 s with a middle one and 2 s with a heavy one. The disc can also be off. A push that is twice as hard takes twice as long.
    - *The edges of the track* end the turn. When the disc gets to the first frame going back, or to the end going forward, the push is over at that moment. The disc stands at that edge for one `gap`, and then the release goes out. So a deck that plays begins at the first frame at once, and a paused one rests there. At the end, both stand at the end. While the end isn't known yet at the push, because the file is still being decoded, only the start counts. A hand that holds the disc can still pull it before the start (rule 63). If it pushes further out from there, the disc goes to the edge at once.
    - *Where the reports come from:* the sound thread makes them, at least one for each 5 ms, with their own `at`. So a window that is late never makes the disc stutter.
    - *A new touch* catches the disc at once.
    - *Play and Pause* during the turning change the speed that it goes to. So a Pause lets the disc run out, as when the motor of a turntable is switched off. *Cue, a new track and another sound card* end the turning first: the release goes out before the press. *Cue on a paused deck* ends it too, but there the release goes out right after the press. So the cue point comes at the place that was heard, as in rule 66, and the track stays where the disc was when it let go. All other presses are as under a hand.

### Exact rules: loop sizes, beat jump, nudge and slip

Why each one is as it is, and what goes wrong elsewhere, is in [the note](notes/05-loops-jumps-slip-nudge.md).

The *deck's place* is the track frame that belongs to an output frame when nothing blends: the laps, the jumps and the hand are in it. *Under a hand* means from the output frame where a touch counts to the one where its release does.

**Counting in beats**

71. **Beat numbers.** The beats of the list have the numbers 0, 1, 2 and so on. A number with a fraction lies between two beats, in a straight line. Outside the list, beats go on in both directions with the first or the last gap. `place(x)` is the place of number `x`, and `number(p)` is the way back. Here a beat on the very end of the track counts, as in rule 28, and later ones don't exist, also for the ghost of slip. With fewer than two beats, nothing can be counted: an automatic loop and a beat jump do nothing. A size in beats is a number from 1/32 to 64. Any other value does nothing.

**Jumps**

72. **A jump that nobody could foresee** is the way back after halving, a beat jump or a return of slip. The deck's place changes at once, at `at`. The sound follows in one blend, with the volumes of `core::blend_at`, that starts at `at` and lasts `LOOP_SHORT_MS`, or half the loop if a loop is on and that is shorter. So a beat of the new place that falls after the blend is whole, and one that falls inside it loses as little as after a late Exit (rule 29). While another blend of two places is still going on, the new one starts as soon as that is over. It then goes straight to where the deck is by then. So ten quick presses add up, and make at most one more blend. If the sound is already on the right place, there is nothing to blend. The same at the frame of a start: the new place is then simply the starting point. **With a loop on,** its next lap can begin before the blend would be over, or less than `LOOP_SHORT_MS` after it. The new sound is then that next lap from the first frame of the blend on, as in rule 31, and there is no other blend for that lap. Otherwise the blend of the loop would come too late and smear its first kick. A return by Play (rule 90) does the same when the next lap begins less than `LOOP_SHORT_MS` after `at + S`: it rises in that next lap. Rule 35 holds here too. *Known limit:* with key lock, hands that let go one shortly after the other in slip make one blend each, and not one more at most. The sound can be slightly louder for a few milliseconds then. At 192 kHz with key lock and slip, hands that let go less than 2 ms apart can cost more than half a block, and so can two presses of Play after each hand when the hands are less than 10 ms apart. No hand is that fast. So whoever sends the reports of the wheel must not begin a new touch more often than every 5 ms. With hands or presses of Play that are closer than that, the block size can also change the last digit of the sound, about -130 dB (2 of 2,900 random scripts).
73. **What was heard, after a jump.** For the presses that come after it, a beat jump and a return of slip by Exit count from their own `heard` on, not from `at`. For a press whose `heard` lies between those two moments, the place that was heard is the place that the deck would have had then, had it already jumped. So Pause just after a jump doesn't undo it, and Loop in marks a place on the new side. A press whose `heard` lies before the `heard` of the jump gets the place without the jump. All this also goes for a press that finds the starting point (rule 10), when the jump came after the 2 ms of that start. A jump during those 2 ms moves the starting point itself (rule 80), once, for every press after it, whatever that one heard. A jump that took effect before a start, or at its frame, never changes what a press finds as the starting point of that start. A return by Play is a start: what was heard before `at + S` is its starting point, as in rule 10. A return after a hand counts from its own `at`, because a release has no `heard`.

**Loop sizes**

74. **A loop of beats** is one whose length was counted in beats: by Loop out with quantize on (rule 28), also when its start isn't on a beat, or because its size was given (rule 75). It has a number of beats. Every loop keeps the fraction of its start, next to the whole frame where its laps begin. The length of a loop of beats is always `place(number(start) + beats) - start`, with that fraction. So it stays on the beat on live drums too. Any other loop has only a length.
75. **Automatic loop.** Turns on a loop of the given number of beats, in one press.
    - The start is the place that was heard, as in rule 27. With quantize on, it is the beat of rule 18. For 1/2, 1/4, 1/8, 1/16 and 1/32, each beat is cut into parts of that size, and it is the nearest of those points instead (the earlier one when it is exactly between two). So a loop of a quarter can catch the hi-hat between two kicks. If rule 18 finds no beat, or the point is outside the track, it is the place itself.
    - If the end would be more than one frame after the end of the track, when that is known, the number is halved until it fits. That one frame is the one of rule 28: only the start was rounded. It is counted from the whole frame of the start: that frame plus the length may be the end of the track plus 1, and not more. If that makes it smaller than rule 76 allows, nothing happens. The loop is never cut to fit, because then it would be out of time.
    - From there on it is as after Loop out (rules 28, 31 and 33): a start that is still ahead is played into, an end that is already past sends the track back by whole lengths, and it works on a paused deck. It cancels the same way back as rule 28, and forgets the marked start.
    - The cue point doesn't move.
    - With a loop on, the start stays and the size changes to this number, made to fit in the same way (rule 76). It is a loop of beats from then on. A press with the number that it has does nothing.
76. **Halve, Double and another size.** The start never moves. A loop of beats gets half or twice its number, and any other loop half or twice its length. If the loop would be shorter than 10 ms or than 1/32 of the beat that its start lies in (exactly that long is allowed, and a thousandth of a frame is left for rounding), or if Double would put the end more than one frame after the end of the track, the press does nothing. Double can go above 64 beats. Without a loop, and under a hand, it does nothing either.
    - The laps count from 0 again, from the newest lap that sounds. A blend that has begun goes on, and until it is over the position is the one of before. From the end of that blend on, it is the one of the newest lap, also when that is still before the start of the loop. Rule 32 would keep the old one there. The same when the new size, or an Exit, comes after the blend is over and before that lap has reached the start of the loop: the position is the one of the newest lap, because that is what sounds.
    - If the deck's place is at the first frame of the next lap (`start + O(1)`) or after it, it goes back to the last lap that has begun there, minus the biggest `O(k)` that doesn't take it before the start. That is a jump of rule 72, so the beat goes on. It counts from `at`, and not from `heard` (rule 73). So a press that heard the starting point still finds it where it was. Only during the 2 ms of a start does the starting point go back too, as in rule 80. If that start rises in another lap than the one of the reported position, both count from the lap of the reported position. On a paused deck it makes no sound.
    - Otherwise the sound doesn't change.
    - An Exit that comes later never goes back to a lap from before the change (rule 29). If it heard the old lap after the change, while the blend was still going on, it goes back to lap 0 of the new count: that takes back every jump that hadn't begun yet. A Pause that heard one ends up in the loop as in rule 33. When a jump went straight to the next lap (rule 72), an Exit doesn't go back from that lap either, also when its `heard` is earlier.
77. **The rest.** The fraction of rule 30 is not dropped any more. `O(k)` is the whole number of track frames nearest to `k × length + rest`. `rest` is 0 at each start. When the laps count from 0 again without a start, or when a loop ends, it becomes what was left at the lap `k` that played: `k × length + rest - O(k)`. After a way back of rule 29, that is the lap that it went back to. At the release of a hand (rule 69) the rest is carried on too. A new size or a jump at the frame of a start makes a start at the new place, so `rest` is 0 there. Where a paused deck goes back into the loop (rule 33), `O(k)` is calculated with a `rest` of 0, because the next start begins with that. A lap can begin one frame earlier or later than it would without the rest. So a hundred loops or halvings in one track don't add up to anything.

**Beat jump**

78. **The distance.** The deck's place moves by a number of beats, forwards or backwards, and never to the grid. It moves by `place(q + beats) - place(q)`, each of the two rounded to a whole frame, the later one when it is exactly between two. `q` is the number of the next beat after the deck's place at `at`. So the next kick comes exactly when it would have come, also on live drums, where no two beats are the same length. Only when less than a quarter of the beat has gone, `q` is the beat before, or a kick could sound twice. For 1/2 of a beat and the smaller sizes of rule 75, the same holds with the points that are used there. So the deck stays as far from the beat as it was, whether it is a little early or late. A deck at normal speed still plays the exact numbers of the file, and on steady beats, jumps there and back end where they began. Quantize plays no part.
79. **In a loop,** the start moves by that number of beats, and the place by the same distance as the start. A loop of beats keeps its number, and any other loop its length, also when beats that aren't steady make it shorter than rule 76 allows. The laps go on. If the length changed, because the beats aren't steady, the laps count from 0 again as in rule 76.
80. **It does nothing** under a hand, without a track, or when the place would be before frame 0, or at the end of the track or after it. When a hand has left the playing deck before frame 0 (rule 63), the jump counts from that real place, and not from frame 0. The same when the loop that is on would end more than one frame after the track. On a paused deck the position moves, without a sound, also from the end of the track. The cue point and a marked start stay where they are. While Cue is held it jumps, and the release still goes back to the cue point. A start that is still in its 2 ms, or that waits for the decoder, takes its starting point along.
81. **Not decoded there yet:** the old sound falls in its blend, and the rest is as in rule 24: silence that counts as missing, while the position goes on. The return of slip does the same. The fall is always finished first, also when a second jump is back in a decoded part before that. So the same sound is never there twice.
82. **Key lock.** After a jump of rule 72 the new sound is natural until a grain machine is ready, as in rule 51. It no longer begins on its line. It begins where it will be exactly on its line at the first beat of the list that it meets before the stretched sound takes over, or, if there is none, halfway. So the first kick after a jump is in time at any tempo. An Exit, a new size that takes back a jump (rule 76) and each jump of a loop, also after a late Loop out, look for that beat too: the first one that the new sound meets before the stretched sound takes over and before its lap is over. If there is none, they stay on the line at the frame where the blend ends, as in rule 51. That frame is nearly always on a beat already. But a loop of less than a beat can end between two beats, and then the next kick was up to 8 ms off. **No jump, but a natural sound that stays longer:** an Exit or a new size during a small loop lets the natural sound go on past the jump that would have put it back on its line. When it comes to a beat before the stretched sound takes over, it goes over at `at` to a natural sound on the same lap that is on its line at that beat. The blend lasts 10 ms, or until the kick if that is sooner. When less than `LOOP_SHORT_MS` is left until the kick, nothing changes.

**Nudge**

83. **With keys.** `Bend` adds to the tempo as long as it is held: 0.02 is 2% faster. From -16% to +16%, like the tempo, and 0 when the key comes up. The speed is 1 plus the tempo plus the bend. It moves as in rules 41 to 46 and 65, and `Status::tempo` doesn't show it. A new track, a pause and another sound card leave it as it is. Whoever sends it must send 0 when the window closes.
84. **With the edge of the wheel.** A nudge is a distance. A report says how far the edge wants the track moved so far, in seconds of music: one total since the deck was made, so a lost report does no harm. The path of that total is smoothed as in rules 56 and 57, with `gap` and `smooth` of the same device, and without touches or releases. The deck's place moves by the change of that path, on top of its own speed. So the same turn always gives the same distance, fast or slow, whatever the blocks. It has a way in of its own, for 1,000 reports.
85. **Its limits.** A nudge changes the speed by at most half the normal speed, either way. What is more than that is lost. While the deck is paused, while a start waits for the decoder or is in its 2 ms, and as long as the track follows a hand (rule 59), the way counts for nothing, now or later: afterwards, only the change of the smoothed path from then on moves the track. Only the ghost of slip takes it (rule 88). A sound that falls keeps its line (rule 43), at the speed it had when the fall began, with the nudge of that moment. So a sound that begins to fall in the 2 ms of a start falls without a nudge. After a start, the first step of the edge that counts is the one from the output frame `at + S` to the next. When the edge is turning by then, the speed changes there at once, and that corner is accepted (see the row "Nudge, clicks"). Whoever has the wheel can move a deck that stands still with the edge, through reports of a hand. The player does (rule B13 of [screen/SPEC.md](../screen/SPEC.md)).
86. **What it doesn't change.** The volume, the loop and key lock stay as they are: with key lock on, the pitch stays. Rules 45 and 46 count nudges like moves of the tempo. To find the frame where the next lap comes, the deck takes the speed of this output frame, with the nudge in it, as if it stayed like that. After one, the position can have a fraction, as in rule 44.

**Slip**

87. **Slip is a switch.** It stays on until it is switched off, or until a new track comes. When it is on, three actions leave the track running in secret: a loop that is turned on, a hand that touches, and Pause. The first one only counts when the deck plays, not while Cue is held, and not under a hand that isn't one of these actions. What was already going on when slip was switched on doesn't count.
88. **The ghost** is the place where the deck would be without the action. It begins at the deck's place at the `at` of the first action, and moves at the speed that the deck would have if it simply played on. So the tempo and the bend count at once, as in rule 41, also under a hand, where rule 65 makes the deck itself wait. A start, a glide of the tempo or a release that is going on at that moment goes on in the ghost, a release with both of its parts and with the glide of its hand (rule 59). If a start still waits for the decoder at that moment, the ghost doesn't wait with it: for the ghost, it is a start at that frame, so it leaves the starting point `S` frames later. A nudge moves the ghost and the deck alike, and in a pause or under a hand only the ghost. More actions can begin inside the first one, and they keep the same ghost. It lasts until none is left: no loop that was turned on in slip, no hand, and no pause.
89. **The ghost and loops.** A loop that was on before the first action is part of the ghost: the ghost goes round it, and Exit and a new size do to it what they would do to a deck that is there. The rest of rule 29 doesn't apply then. A loop that was turned on in slip leaves the ghost alone, and so do its Exit and its new sizes. That loop has a second place, *the place in the loop*: where the deck would be there without the hand and the pause.
    - It begins at the ghost when the loop is turned on, and moves at the same speed. If the ghost is past the end of the loop by then, it goes back by whole laps, as after a late Loop out.
    - It goes round the loop like a deck (rules 30 and 77), and a new size does to it what rule 76 does to a deck that is there. So after Double, a hand comes back to the part of the loop that was playing. While the deck itself plays in the loop, it is where the deck is. While it doesn't, this place makes no sound, so it has no blends either: a new size counts from the lap that it is in, also just before the end of the loop. The same goes for a ghost in a loop that was on before.
    - A beat jump moves it by the same distance as the start of the loop (rule 79). The ghost itself jumps by the same number of beats, but from its own place (rule 78), always by whole frames, and never before frame 0: it stops at the first place that it can reach there by whole frames, so a ghost with a fraction keeps it. So both stay on the beat on live drums too.
    - After a return, both go on for as long as the ghost lasts. `Status::ghost` shows where Exit goes.
90. **The return.** It is a jump of rule 72, to the ghost, or to the place in the loop if a loop is on that was turned on in slip. Its blend lasts as long as rule 72 says, whatever length is set for the blend of a loop, also when it comes during one. It happens
    - when the hand lets go and the deck plays,
    - at Exit, if the loop was turned on in slip, no hand is on and the deck plays. The rest of rule 29 doesn't apply then,
    - at Play after a pause: a start (rule 4) whose starting point is the place that it goes back to, at the frame `at + S`. That one can have a fraction. From `at` on, the deck moves with it, so a new tempo or a nudge in those 2 ms counts too. It doesn't wait for the decoder (rule 81), and with key lock it is a jump of rule 82.
91. **After a hand,** the old sound goes on along the path of its own hand, with the glide of rule 57, while it falls. The new one is at full speed at once: the deck doesn't take `RELEASE_MS` to start again. That holds for a hand that still moves too. The two parts of rule 59 are for a deck that shares its place with the hand, and here only the old sound keeps the speed of the hand. The earlier path never moves the new sound, and a new touch never moves the old one. Rule 69 doesn't look at the loop, which stays on. `Status::hand` is false from the return on, unless the ghost itself still follows the glide of an earlier hand, and then it is false when that glide ends. From that same moment on, the tempo, the nudges and the laps count. A higher touch number without a release (rule 60) is no return: the ghost goes on. If the deck is paused when the hand lets go, nothing returns: the position is where the hand left it.
92. **The end.** The ghost goes on past the end of the track, in secret. If it is there when the deck returns to it, the deck pauses at the end (rule 12), and the old sound still falls, as in the blend of rule 72.
93. **What ends slip without a return.** Any press of Cue, a new track, and switching slip off forget the ghost, and move nothing. The action itself goes on as it would without slip: a loop stays on, a hand stays on, a pause stays a pause. When the sound card changes, the ghost and the place in the loop wait as long as the deck does in its new start (rule 26), so they stay whole laps apart.

**With the earlier rules**

94. Rule 22 holds for the new presses too, except `Bend`. Rule 67 holds for an automatic loop that is pressed under a hand while no loop is on. Presses that need a track do nothing without one, and so does an automatic loop at the end of the track, like Loop in.

## How it is built

Everything is in `engine/`, as one Rust workspace.

| Part | Job | Rule |
|---|---|---|
| `core` | The engine: position, step, loops, blends | Knows nothing about files, screens or sound cards |
| `stretch` | Key lock, behind a small interface | The library inside can be swapped |
| `decode` | Turns a file into numbers | Runs on its own thread, and gives the first seconds before the whole file is ready |
| `load` | Brings a song from a stick to a deck: gives the track as soon as its first second is ready, and says at the end whether the file is the expected one ([how](play/README.md#how-a-song-loads)) | One thread reads the file, once. The decoder and the checksum get the same bytes. Whoever asks never waits. It also refuses a song that needs more than a third of the memory. `play`, the shelf of the program with the screen and the player without a stick use it |
| `beat-finder` | Finds the tempo and the beats of a whole track, or says that there is no steady tempo ([how](notes/06-beat-finder.md)) | Runs on its own thread, never in the engine. Uses no other library |
| `bar-finder` | Listens to a track with the AI model Beat This!. It helps `beat-finder` to choose the grid, and knows the first beat of the bar | Runs on its own thread. The file of the model is not in git: it lies next to the program, and everything else works without it |
| `bench` | Presses buttons from a script, saves the sound, measures it | Runs without a sound card and faster than real time |
| `live` | Runs the engine in real time: gives each press its moment, tells the window what is heard now, counts what is late | Knows no window and no sound card. Same rules as `core` |
| `app` | A plain test window for the Mac | Only for trying things. Not the design of chapter 4 |
| `play` | Plays and times a track without a window, from a script or the keyboard, and compares two versions ([how](play/README.md)). It also plays a song from a stick of the [music library](../library/README.md), with the beats that are on it | Runs the engine through `live`, as the window does. Only reads the stick. Looks for beats only when it is asked to, with `beat-finder`, and never when somebody may have said something about them. Uses only the interface that every version since step 5 has |

- **The track** is held as 32-bit floats, left and right. It records how much is decoded so far, because playing can start before the end is ready. Reading past that point gives silence and adds to a count of missing sound.
- **The beats** are a list of positions. A steady tempo is a list with equal gaps. That way, live drums need no new code later.
- **Presses** reach the engine through a queue that never waits. If the queue is full, the sender keeps the press and tries again. A release is never lost.
- **The position** is exact. After 100 repeats, a loop has drifted by less than one number.
- **Reading between two numbers** uses a filter good enough to add no audible noise, and avoids false high notes when the step is bigger than 1.
- **At normal speed with nothing pressed,** the output is exactly the file, bit for bit. Only numbers below -400 dB become 0, because a processor calculates them very slowly.

### Rules for the code that makes sound

`core`, `stretch` and the sound card's side of `live` run inside the sound card's deadline. In that code:

1. No memory is reserved or freed. That includes the last reference to an old track: it is sent back and freed elsewhere.
2. No lock, no file, no log, no system call. No table calculated at its first use: that block would be late once in each program.
3. No panic. A bad value (not a number, too large, out of the track) is limited at the entrance.
4. Every loop in the code has a fixed maximum length.
5. The result doesn't depend on the block size. Blocks of 1, 64, 127, 256 and 512 give the same sound.

A test build stops with an error if rule 1 is broken.

## What we already know

- **Cutting clicks.** In the lesson's drawing, hiding the jump in 2 ms left a click at -43 dB. Blending both places for 10 ms brought it to -89 dB, the same as no jump.
- **That was not enough.** The owner still finds it "not really smooth". Step 2 compared lengths from 5 to 60 ms and four kinds of curves ([note](notes/02-loop-blend.md)). By our own score, 40 ms that end on the beat came out best. By ear they didn't: in two blind tests, the owner gave 10 ms 5 out of 5 both times, and 40 ms 2 and 3. So `LOOP_MS` is 10 ms.
- **Mixxx** starts reading before the loop start so it can blend the end into it: [`readaheadmanager.cpp`](https://github.com/mixxxdj/mixxx/blob/1a41440/src/engine/readaheadmanager.cpp#L211).
- **Loops with key lock are a known trap.** Pioneer fixed popping in loops with quantize and Master Tempo on the CDJ-2000NXS2, in firmware 1.80.
- **Signalsmith Stretch looks good for key lock.** We tried its Rust wrapper, `signalsmith-stretch` 0.1.3, on a server (Intel i5-10505), with a kick every half second at +4%:

| Setting | Works behind by | Kicks land | Slowest block of 256 (deadline 5.8 ms) |
|---|---|---|---|
| Default | 118 ms | 0.3 to 0.4 ms late | 0.79 ms |
| Cheaper | 138 ms | 0.1 to 0.2 ms late | 0.16 ms |
| 40 ms slices | 39 ms | 0.3 to 0.4 ms late | 0.26 ms |
| 20 ms slices | 20 ms | 0.2 to 0.3 ms late | 0.23 ms |

- **We didn't measure how sharp the kicks stay.** Shorter slices react faster and may damage the bass. Step 3 decides.
- **That delay can be hidden.** The track is in memory, so key lock can read ahead. After a jump it must be filled again, and doing that in one block may be too slow on a Raspberry Pi. The end of a loop is known in advance, so its start can be prepared.
- **Building the wrapper needs clang.** Without it, set `BINDGEN_EXTRA_CLANG_ARGS` to the compiler's own headers, or write our own small wrapper.
- **How others test** ([note](notes/00-testing-and-design.md)). Mixxx compares its sound with stored recordings, which break each time a library changes. OpenDeck's tests run in real time and depend on the load of the computer. Neither tries several block sizes or random presses, and neither notices memory reserved in the code that makes sound. Our bench does all of it, with a clock it calculates itself.
- **One thread makes the sound, as in Mixxx.** OpenDeck prepares sound on a second thread and keeps some of it ready. There is room for 300 ms, and about 30 ms are in it at normal speed. Play still starts at once, but a change of tempo can wait behind that sound, and emptying the store at the wrong moment once cost it the first kick. We only go there if a Raspberry Pi can't keep up in step 5.
- **The whole track stays in memory, as in OpenDeck.** Mixxx keeps small pieces of it, to serve four decks at once. Our way has a limit: 3 hours take 3.8 GB at 44.1 kHz, more than the 4 GB Raspberry Pi can give. A Mac has room. Chapter 5 decides what the player does with such a file.
- **A sound card can ask for much more than usual.** On a Raspberry Pi, OpenDeck was asked for 2,206 frames at once instead of the usual 1,103, and lost sound while its sound used only 20% of one core. The bench must send blocks that are too big, late and changing.
- **Never trust the position alone.** OpenDeck once showed the right beat while the sound came 75 to 79 ms late. The bench measures the sound itself, and compares it with the position the engine reports.

## How we measure

The bench measures all of these on every change. The targets are a starting point. Changing one needs a reason in [DECISIONS.md](../DECISIONS.md).

| We measure | How | Target |
|---|---|---|
| Which number is read | A track where each number encodes its own place | Exact at normal speed. Loops drift by less than 1 number after 100 repeats |
| Clicks | A track of low notes only. What appears above 3 kHz around a jump was made by the engine | Below -80 dB. On real music, which has high sounds of its own: at most 6 dB above the same music with no jump |
| Loop hold | A track with one constant value on both sides, through jumps, late Loop out, Exit during a blend, a waiting way back and two Exits, at 5, 10 and 40 ms | Within 0.01 dB |
| Beat | A track of kicks. Where each one lands on each side, against where it should, how loud it is, and what is left when the right kick is taken away | 0.1 ms without key lock, 1 ms with it. Without key lock also: within 0.1 dB, and nothing left above -60 dB. In the blend of a loop whose length has a fraction, two laps are up to half a frame apart (rule 30), and there it is -45 dB, for files of 44.1 kHz and more |
| Position | The place that the engine reports, against the place that is heard in the same frame | Less than 1 number |
| Kick sharpness | How fast the kick rises with key lock, against the original | As good as the best engine we compare |
| Pitch and speed | A pure 440 Hz note | Pitch within 1 cent (a hundredth of a semitone). Speed within 0.001% |
| Noise added | Pure notes at every tempo from -16% to +16%, and between every two usual rates | Below -90 dB |
| False notes | A note too high for the card, or close to half the rate of the file, can come back as a wrong, lower note. Notes around both limits, for each two rates | Below -90 dB up to 20 kHz, the highest a young ear hears |
| Loudness of high notes | Pure notes up to 20 kHz, or up to 90% of half the lower rate when that is less | Within 0.1 dB |
| Press to sound | From the time of the press to the change in the speaker | The sound card's own delay, 1 block and 3 ms: 2 for the start and 1 for a thread that wakes up late. The same each time to within 1 ms |
| Wheel, delay | The time between a movement and its sound, on top of the delay of a press | Always the same to within 1 ms. At most 24 ms with a trackpad, and 5 ms with a wheel that reports every 1 ms |
| Wheel, place | The sound against the path of a hand that moves smoothly, that delay later: 60 ms each way, 4 times a second, then a stop, and 1,000 turns | Less than 1 ms of music during the scratch. Exact after a stop, and after 1,000 turns |
| Jumps | Tracks of kicks, steady and drifting. The first kick after a beat jump, a halving, a late automatic loop and a return of slip | The targets of "Beat", at every tempo, with the tempo moving and with key lock. With key lock: 1 ms, also after a jump, and the loudness and the rest of the kick aren't judged |
| Slip, hour | The ghost against the place where a deck would be that got the same tempo moves and nudges, and no slip. That place is calculated | Less than 1 number after an hour of loops, scratches and pauses. The normal report plays 1 minute, with a limit 60 times smaller. `DECK_SLIP_HOUR=1` plays the whole hour |
| Nudge | How far the track has moved after a turn of the edge, against the way that was asked. Slow and fast turns, blocks from 1 to 512 | Less than 1 number |
| Nudge, clicks | The low notes of the first row, under slow and fast turns and both keys, with and without key lock | Below -80 dB. With key lock: below -75 dB on cards up to 48 kHz, and below -70 dB on faster ones. When a nudge goes on during a start: below -60 dB with usual turns, and below -45 dB with the hardest ones, because the edge counts for nothing in those 2 ms (rule 85), so the speed changes at once after them |
| Wheel, false notes | A high note under a hand at 2, 4 and 8 times the speed, forwards and backwards | Below -60 dB |
| Wheel, clicks | The low notes of the first row, under a hand that touches, turns, trembles, taps and lets go, with a loop and with key lock. It takes at least 12 ms to turn around, because a real hand has weight. Turns without any time are measured and shown, without a limit | Below -80 dB. Five rare cases may be louder: a stop or a new track in the middle of a turn in 12 ms, below -75 dB. A release right after the quickest scratches on a trackpad (6 turns a second at twice the normal speed), below -70 dB. A hand that lets go while it moves backwards faster than normal speed, below -70 dB. One lost report during a steady push faster than normal speed, below -70 dB. And a turn in 12 ms at twice the normal speed or more, in a loud place of the low notes, below -65 dB: the volume then goes through 0 in 4 ms |
| Time per block | The slowest block of 256 numbers in a 10-minute script | Below 10% of the deadline on the server, for files up to 192 kHz. On a Raspberry Pi, measured in chapter 5 |
| Memory | Everything except the track itself | Below 20 MB |
| Time to first sound | From opening a 7-minute MP3 to a track that can play | Below 0.24 s. OpenDeck publishes that figure for a 5-minute MP3 on a desktop computer, measured a little differently |

**One command runs the bench:** `cargo run --release -p deck-bench`, in the `engine` folder. It is the same on the server, on the Mac and on a Raspberry Pi, so we can use it the day we have one.

**Checks on GitHub.** Every engine pull request runs all tests on Linux and Linux ARM and tries the Mac app on Apple Silicon. On a draft, that one Mac builds the app, runs its tests and checks playback. Marking the pull request ready for review adds the full Mac engine tests and sound report after both Linux suites pass. Each new commit on a ready pull request and each push to `main` gets the full checks. Check both Mac results before merging.

The [workflow summaries](../.github/workflows/timings.yml) show how long each job waited, built and tested. These times measure the checks themselves.

Time and memory are measured on one quiet machine, never on GitHub's. The results of the last accepted version are kept in `engine/bench/baseline.json`. A change that makes a number worse says so, and says why it is worth it.

### Performance audit

**Step 6. Which part of the engine takes the most time when a block is close to being late?** Start with the version saved before step 6: commit `61c5302`, which [`before-after.sh`](play/before-after.sh) builds by itself. Record its commit, the machine, the Rust version, the build settings and the command so we can repeat the test.

1. **Time a small edit separately.** Build once for development and once for release. Change one line and time both rebuilds. Check that the development build reuses compiled work (incremental compilation). Undo the edit and use the release build for playback measurements.
2. **Find the expensive work.** Measure where the processor spends its time during playback, key lock, short loops, jumps and scratching. Look for calculations repeated for every sample that could run once per block or once per track. Run the [memory check](#rules-for-the-code-that-makes-sound) through the same actions.
3. **Check what Rust produces.** In the slowest parts, inspect the instructions for SIMD, where one instruction works on several samples at once. Check whether a library needs a feature enabled to use the processor. Try one compiler or library setting at a time against the ordinary release build.
4. **Compare the sound and the time.** Repeat the same tracks and button scripts on the same quiet machine, with the same sample rate and block size. Turn off the profiling tools for timing. Record the slowest block, late blocks and memory use before and after each change. Run the [sound checks](#how-we-measure) on both versions. Keep a change only if its gain repeats and the sound still passes.

Write the results and the choices in the [chapter 2 report](../chapters/02-the-sound-engine/README.md). If the original wins, record that too.

**Chapter 5, on the Raspberry Pi 5.** Compare the version saved before step 6 with the one we kept, on the same board. Check for ARM's SIMD instructions (NEON) in the expensive parts. Repeat the bench and the 30-minute playback test on each version. Record both results in chapter 5, including any late blocks.

### Edge cases

Each one becomes a test.

| Group | Cases |
|---|---|
| Loop presses | Out 1, 20, 60, 120 and 200 ms late. Out exactly on the beat. Out early. Out before In. Out twice in 10 ms. In and Out in the same block. Out several loop lengths late |
| Loop shapes | 1 beat, 1 bar, 64 bars. With quantize off: 20 ms and any odd length. Starting at number 0. Ending on the last number. Longer than the track |
| During a loop | Tempo from -16% to +16% in one move. Key lock on and off. Pause and play. Cue. Scratching out of each end. Exit exactly at the jump |
| Cue | 20 presses in one second. Release and Play in the same block. Cue on the first and last number. Hold across the end of the track |
| Wheel | Back past the start. Past the end. Direction changes every 50 ms, and two in one block. A hand that stays still for a minute. A release that arrives late or twice. A touch during the blend of a loop, during the 2 ms of a start, and during the last release. Reports that come late, twice or with the same moment |
| Key lock | Switched during a kick, during a blend, at 0% tempo, 50 times in a second |
| Loop sizes | Halving in the first half and in the second. 1 ms before and after the new end. Twice at one frame. During the blend of the loop. Then Exit or Pause at once. Doubling in an odd lap, and at the end of the track. 100 halvings and doublings. A loop of 1/32 at blocks of 1 to 512. A loop made by hand, and one of 3 beats. Live drums |
| Beat jump | 20 in a second, with and without a loop. Two at one frame. There and back 100 times. Then Pause, Loop in or Exit before it is heard. Exactly on a beat, a thousandth of a frame before it, and halfway. Before the start and past the end. A kick that is only in the new place |
| Slip | A scratch inside a slip loop, and a loop under a slip scratch. A loop that was on before. Tempo moves and nudges meanwhile. Pause, then Play much later. The ghost at the end of the track. Cue, a new track and slip off in the middle of it. A backspin that goes on after the hand has left |
| Nudge | A turn during a blend, a stop, a start and a move of the tempo. Across 0%. More than the limit. Both keys. A key held while a new track comes |
| Tracks | Mono. 48 and 96 kHz files on a 44.1 kHz output, and the reverse. 1 second and 3 hours long. Silence. Full volume. Live drums. No beats at all |
| Files | MP3, AAC, ALAC, FLAC, WAV, AIFF. Cut in the middle. Damaged. Wrong extension. Empty. MP3 with silence added at the start by its encoder. Tags with a picture after the sound of an MP3: they are never played |
| Sound card | Blocks of 1, 64, 127, 512, and sizes that change. Sample rate that changes. Card unplugged |
| Random | Thousands of random scripts, repeatable from a seed. After each one: no bad value, no click above the target, a position inside the track, and the same result at every block size |

### Comparing with others

- **Mixxx and OpenDeck:** same track, same presses, sound recorded, same measurements. Find out how to drive them without a person first, and give that at most half a day. They are used for testing only. No line of their code enters ours.
- **CDJ-3000 emulator** ([cdj3k-emu](https://github.com/NTSR-Division/cdj3k-emu)): good for what a loop does, bad for delays and glitches, because its authors say it adds 30 to 80 ms and can pop. It needs Pioneer's firmware. **Read Pioneer's terms and ask the owner before using it.**
- **Blind test:** clips at the same volume, in random order, named A, B, C. The answers are saved before the names are shown.

## Test tracks

- **In this repo:** tracks we calculate ourselves (places, notes, kicks, silence).
- **The owner's music never enters this repo,** nor does any clip or measurement that names it. The bench finds it in the folder given by `DECK_TRACKS`.
- **Beats for the owner's tracks** come from a small text file next to each track, with the BPM and the time of the first beat. `Song.mp3` has `Song.mp3.beats.txt` ([what is in it](app/src/beats_file.rs)).

## The test window

A plain window with the waveform, the position, the loop, the count of late blocks and the count of missing sound. It must be a window and not a terminal, because Cue needs to know when a key is released.

A block is **late** when making it took longer than it lasts, when it was ready after the moment it had to leave, or when the card jumped ahead because nothing was ready. When the computer sleeps, nothing counts as late. The Mac also says itself when it was overloaded: the window shows that count next to ours. In the 30-minute test, both must be zero.

| Key | Does |
|---|---|
| Space | Play and pause |
| C | Cue, held or tapped |
| I, O | Loop in, Loop out. O exits a running loop |
| Q, K | Quantize, key lock |
| B | Length of the blend at a loop's jump. It starts at 10 ms, and goes to 5, 40, 20, 15 and back. For comparing by ear |
| Up, Down | Tempo by 0.1%, with Shift by 1%. Held, they repeat |
| R | Tempo back to 0% |
| Trackpad, dragging on the large waveform | Hand on the wheel |
| L | Automatic loop, with the size on the screen, 4 beats at first. O exits |
| H, D | Halve and double the loop. Without a loop, the size on the screen |
| Left, Right | Beat jump, by the number on the screen, 4 beats at first. With Shift, they halve and double that number |
| N, M | Nudge: 2% slower or faster while held, with Shift 4% |
| S | Slip |
| Trackpad, two fingers sideways | The edge of the wheel. On a paused deck, a hand on the wheel |
| W | Switches what a drag means: the drawing moves with the finger, or 400 points are one turn of a CDJ wheel, 1.8 seconds of music |
| V | Changes the weight of the disc for a drag (rule 70a): off, light, middle, heavy. It starts at middle, and counts from the next push |

GitHub builds the program for the Mac at each step. The owner gets one command to copy that downloads and starts it.

## Who does what

The work uses the `orchestrate` skill, with the changes below. They replace the skill's own models and limits.

| Role | Model | Job |
|---|---|---|
| Coordinator | Claude Opus 5.6, extra high effort | Writes the interface, splits the work, merges, runs the checks, fixes small findings, reports to the owner |
| Readers | Up to three, from different companies: Gemini Neon, Astra 6.3, Opus 5.6 | Read how Mixxx and OpenDeck solve the problems of the step, check each other, and write a note. Write no code or tests in that step |
| Builders | Mostly Gemini Neon, high effort | Each owns its own files. `core` has one builder at a time |
| Test writers | A different model from the builder of that part | Write tests from this file and the interface, **without reading the engine's code** |
| Breakers | Two for each step, from different companies, neither of them the builder. Mainly Astra 6.3 and Opus 5.6 | Try to make it fail. A problem counts when a test or a script shows it |
| Speed | Several models try the same part separately | The bench picks the winner. Only after the part is correct |

**How many:** for a whole step, reviewers included, at most 2 Astra 6.3 and 5 Gemini Neon, and as many Opus 5.6 as there is independent work for (2 until 2026-12-22). The coordinator isn't counted, and up to 3 readers come on top. Use fewer when there isn't enough independent work, and ask the owner before going above. Two agents never edit the same file.

**Since step 5, every agent is Opus 5.6**, also the readers, the builders and the breakers. The owner asked for that on 2026-12-22. The rest stays: test writers don't read the engine's code, and nobody attacks what they built.

**One heavy build at a time** on the shared server. Agents write and review in parallel, and builds wait their turn. While working, run only the tests of what you change, or [`quick-test.sh`](quick-test.sh). It leaves out two slow groups that only check our own test tools, and it says when to run them.

**Work in progress.** [`github-test.sh`](github-test.sh) tests the last commit on both Linux machines only. It costs the shared server nothing, and many can run at the same time. The coordinator does it before each merge, and anyone may do it for work in progress. Only what needs a quiet machine, like how long a block takes, is measured here.

### The loop for each step

1. The readers look at how Mixxx and OpenDeck do it, as described below. They start while the step before is still being built. The coordinator checks the note and adds what is useful to [What we already know](#what-we-already-know).
2. The coordinator writes the interface and splits the step into jobs. The interface compiles before anyone else starts.
3. Builders and test writers work at the same time, apart from each other.
4. The coordinator puts the parts together and runs everything.
5. Breakers attack. What they find becomes a test first, then a fix.
6. The same breakers attack the fixed version. Repeat until a round finds nothing serious. After three rounds, stop and tell the owner what remains.
7. One pull request for the step, with the numbers before and after, and a short list: what we took from each project, what we did differently, and why.
8. The owner tries it. Their ear decides over the numbers.

**Serious means:** a click, a wrong beat, a wrong position, a crash, a late block, a lost press, or a rule of this file broken. Style is not serious.

### Learning from Mixxx and OpenDeck

Before we decide our own design, in every step, up to three agents from different companies read the source of both projects at the same time: [Mixxx](https://github.com/mixxxdj/mixxx/tree/1a41440) and [OpenDeck](https://github.com/audiodestrukt/freedj-3000/tree/38a68a0). They check each other's claims, and the result is one short note in `engine/notes/`.

- **The whole before the details.** How the parts are split, what runs inside the sound card's deadline, how the track is read, how a press reaches the engine. Then how each problem of the step is solved, and which edge cases the code and the tests cover.
- **Neither is right by default.** For each idea, the note says: take it, adapt it or leave it, and why. The readers look for what they do badly, their known bugs and workarounds, and what is only there because of their age or because they do more than we need.
- **The bench decides** when their way and ours both look reasonable. Our targets stay the ones of this file.
- **No code crosses over.** Both projects are GPL and ours is MIT. The note describes ideas and behaviour in plain words, with links to the source: no code, no translated code, no copied tests. The readers write no engine code or tests in that step. Builders and test writers work from the note, without opening either project's source.

### What an agent's brief contains

The goal, the files it owns, the interface, the edge cases it covers, the commands to run and what to report. Reviewers get the code and this file, and not the builder's opinion of it.

### A step is finished when

- Every test passes on Linux and on the Mac.
- No number got worse without a written reason.
- The last round of breakers found nothing serious.
- The owner tried it and said yes.
- The chapter says what was built and measured, and `STATE.md` and `DECISIONS.md` are up to date.

## If it doesn't work

If the test of step 6 still fails after a real effort, or the owner still prefers another engine's loops after step 2, stop and ask. The fallback is in [DECISIONS.md](../DECISIONS.md#decided).
