# The sound engine

**In memory, a track is a long list of numbers. The sound engine reads that list and hands the numbers to the sound card. Play, Cue, loops, tempo and scratching all do the same thing: they choose which number is read next.** Key lock is the one exception.

![The same list of numbers, read in four ways](reading.svg)

## What you just did

| You used | The engine |
|---|---|
| Play | Reads the next number, then the next one |
| Cue | Jumps to a position you marked, and stops there. When the track is stopped, Cue moves the mark |
| Loop | Reads up to the end of the loop, then jumps back to its start |
| Quantize | Moves the marks of the loop onto the nearest beat, so the jump lands in time |
| Tempo | Takes bigger or smaller steps |
| Wheel, to scratch | Takes the steps your hand makes, forwards or backwards |

One position and one step size: that is most of a player.

## What the numbers are

Each number says how far the speaker should be pushed or pulled at one instant. A CD-quality track has 44,100 of them per second for the left speaker, and as many for the right. That makes about 32 million numbers for a 6-minute track, or 127 MB in memory if each one takes 4 bytes.

The numbers are close enough together to draw a smooth curve. When a step lands between two numbers, the engine works out the value on the curve.

## Why key lock is different

Bigger steps make the track faster and its notes higher. Both come from the same step, so changing the step can't separate them. At +4%, every note goes up by about two thirds of a semitone, the distance between two neighbouring piano keys.

Key lock separates them:

1. It cuts the track into short slices. In the drawing they last 20 ms.
2. It reads each slice with normal steps, so the notes stay where they were.
3. Between two slices it skips a little ahead, or goes back a little, to follow the tempo.
4. It fades each slice into the next, at a place where the two curves look alike.

This takes far more calculation than a step, and the joins can blur or move a kick. We measured the simple version in the drawing: some kicks land up to about 16 ms off. It also makes no sense while you scratch, because your hand is supposed to change the pitch. Mixxx, an open source DJ program, [switches key lock off while you scratch](https://github.com/mixxxdj/mixxx/blob/1a41440/src/engine/enginebuffer.cpp#L960-L973), and so does the drawing.

## Why a loop must not click

At the end of a loop, the last number and the first number of the loop have nothing to do with each other. If the engine cuts from one to the other, the speaker is asked to jump, and you hear a click.

So for 10 ms the engine reads both places and fades from one to the other. Mixxx [blends its loops too](https://github.com/mixxxdj/mixxx/blob/1a41440/src/engine/readaheadmanager.cpp#L211).

Pressing Loop out late needs one more thing. With Quantize on, the end of the loop goes to the nearest beat, which may already be behind you. The engine then goes back by exactly one loop length. If you press 60 ms after the beat, you land 60 ms after the start, so the beat goes on.

With Quantize off, the join is still smooth, but the loop is as long as you made it. If it isn't a whole number of beats, the rhythm stumbles at each repeat.

## What a glitch is

The sound card never waits. It asks for a small block of numbers, for example 256, and needs the next block 5.8 ms later. If the engine is late even once, there is nothing to play, and you hear a click or a hole.

So the part that reads the list does nothing else. Opening files, decoding and drawing the screen happen elsewhere, as [we already decided](../../DECISIONS.md#decided).

## The decision: whose engine?

There are three ways to get one. All three can scratch, loop and lock the key.

| | Write our own | Change OpenDeck | Change Mixxx |
|---|---|---|---|
| What it is | A small program in Rust, a language made for fast and reliable programs | [An open source player](https://github.com/audiodestrukt/freedj-3000) that copies the screen and buttons of a CDJ-3000, also in Rust | [A complete DJ program](https://github.com/mixxxdj/mixxx) for a computer, in C++ |
| Size of the code | Only what our list needs | About 80,000 lines | About 305,000 lines, 29,000 of them for the engine |
| Proof on a Raspberry Pi | None yet | Its author measured about 0.6 of one core out of four on a Pi 5 | [TriMixxx](https://github.com/usr-ein/TriMixxx) runs a modified Mixxx on a Pi 4 |
| First sound | Takes longest | Soon | Soon |
| You learn how it works | Yes, we write each part | By reading someone else's code | By reading someone else's code |
| The hard part | Clean key lock, natural scratching and no glitch | Replacing its CDJ screens and habits with ours | Cutting a four-deck program down to one player |
| Licence | Ours stays MIT | If we share it, it must be GPL: whoever gets the program can also get its code and reuse it under the same terms | GPL too |

**We chose to write our own**, and to study how Mixxx solves each problem without copying its code. The reading part is small, as you just saw. The two hard parts already exist as free libraries that work with our licence: [Symphonia](https://github.com/pdeljanov/Symphonia) decodes the files, and [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) does key lock. We can test it early, and every part will be one you understand.

The risk is the wheel: scratching that feels natural takes many tries. If our engine can't pass the test below, we start from OpenDeck, which already runs on the computer we chose.

## What we built

We build the engine in seven steps. [The plan](../../engine/SPEC.md) says what each one adds.

### Step 0: a judge for the engine

Before the engine, we built the thing that judges it: the **bench**. It plays a deck without a sound card, on tracks we calculate ourselves, so the right answer is always known.

- **Clicks.** A click is a sudden step in the sound, and a step holds high sounds. So the bench plays only low notes, under 200 Hz, and listens above 3 kHz. Anything up there was made by the deck.
- **Beat.** It plays kicks and finds where each one lands, how loud it is, and whether its shape changed.
- **Position.** Each number of a special track says its own place. So the bench knows which number came out, and compares it with the position that the deck shows.
- **Speed.** It times every block, and keeps the slowest.

How do we know that the judge is right? We gave it decks that are wrong on purpose. Each one must fail its own test and pass the others:

| Deck | What the bench finds |
|---|---|
| The right one | Nothing. -131 dB above 3 kHz, kicks at 0.00 ms |
| Cuts instead of blending | A click at -8 dB. The limit is -80 |
| Half a millisecond late after a jump | Kicks 0.50 ms late. The limit is 0.1 |
| 3 hundredths of a semitone too high | Exactly that |
| One slow moment | A block that takes 30% of its time. The limit is 10% |
| Left and right swapped, one side silent, a quiet hum, a wrong position | Each one is seen |

The last row was missing in the first version. Two AI models from different companies had the job of fooling the bench, and they did: it said "ok" to a deck with no sound on the right.

In the second round they found a better one: a deck that goes silent for 10 ms at each jump, so softly that there is no click. Every measure looked just before or just after the hole. So now the bench also holds one long note through a jump. A right jump changes nothing in that note, and a hole can't hide.

In the third round both found the same deck: it made the first jump right, and forgot all the others. The bench had only checked the first one. Now it repeats a loop of 60 ms a hundred times and checks every number outside the blends. The right deck has none wrong after 100 laps.

What the bench still can't do: judge a loop shorter than 80 ms by its kicks. In step 2 we compare such a loop with one we calculate.

### Step 1: Play, Pause and Cue

The engine now loads a track and plays it, in a plain window on the Mac. Five parts do the work, and each has one job: read the file, make the sound, give each press its time, show the window, judge the result.

**A press happens in the past.** The sound card plays a few milliseconds after the engine made the sound. So when you press Pause, the engine is already ahead of what you hear. It goes back to the number that left the speaker at the moment of your press. Do it the easy way, and each Pause and Cue lands a few milliseconds late.

**Every press waits the same time.** That time is the delay of the card, one block and 3 ms. A press could often take effect sooner, but then the delay would change with each press, and your hand can't learn a delay that changes.

**A start begins before the cue point.** To avoid a click, the volume has to rise from silence. If it rises on the kick, it eats the attack. So the engine starts 2 ms before the cue point, rises during those 2 ms, and plays the first number of the kick at full volume. A stop falls to silence in 10 ms.

**A file and a sound card can disagree.** Most music has 44,100 numbers per second, and many cards want 48,000. The engine then has to calculate the numbers in between. A simple calculation adds notes that aren't in the music. Ours looks at 70 numbers around each place. The strongest wrong note we found is at -102 dB, far below what anyone can hear.

**Fast on average isn't enough.** The card asks for a new block every few milliseconds, and the engine needs about 1% of that time. But the computer also does other things. If it wakes the engine up too late, the block is made fast and still misses its moment, and you hear a hole. So we count late blocks in two ways: how long each one took, and whether the times that the card gives jumped ahead. If they jumped, the card had nothing to play.

What the bench measured on the server:

| We measure | Result | Limit |
|---|---|---|
| Wrong numbers when the rates are equal | 0 | 0 |
| Loudest click | -115 dB | -80 dB |
| Kicks, against where they should be | 0.000 ms | 0.1 ms |
| From the moment a press takes effect to the full sound | 2.00 ms, always | 2 ms |
| Slowest block, with 8 stops at once | 1.1% of its time | 10% |
| Memory, without the track | 2.3 MB | 20 MB |

**How do we know the rules were understood?** One model wrote the engine from the [26 rules](../../engine/SPEC.md#exact-rules-play-pause-cue-and-loading). Another one, who never saw it, wrote a second deck from the same rules, as simple and slow as it liked. Then both decks got the same random presses, thousands of times, and every number had to agree. That showed two mistakes in the engine, and one rule that could be read in two ways. In one of the mistakes, you let go of Cue around the moment a new track loads, and the engine doesn't notice. The track then plays on, as if you still held the button.

### Step 2: loops

The drawing at the top of this page hides the click of a loop with a blend of 10 ms. The owner tried it and still found the loop "not really smooth". So step 2 had one question: what is wrong when nothing clicks?

**Our first idea was: the blend is too short for the bass.** We calculated ten pieces of music through every jump and looked at each group of notes by itself. A bass note of 55 Hz takes 18 ms for one wave. A blend of 10 ms bends it within half a wave, and that makes a small thump. A held chord stops faster than it ever does in the music. Neither is a click, and we expected both to be heard.

**By our numbers 40 ms came out best, and it must end on the beat.** The old lap falls and the new one rises just before the jump. So the first kick of the loop comes out whole. A blend that starts on the beat eats the attack.

**One thing stays hard.** When the bass at the end of the loop points the other way than the bass at its start, both cancel in the middle of the blend. The bass drops by up to 13 dB for a few hundredths of a second. No volume curve can repair that. When both point the same way, nothing drops.

We also recorded two free DJ programs on the same track, with the same loop of four beats:

| | How it jumps | Length of the loop |
|---|---|---|
| Our engine | A blend of 10 ms, the same at each lap | Exact. The fraction of a number is carried into the next lap |
| Mixxx 2.4 | A blend of 0 to 40 numbers, less than 1 ms, different at each lap | Exact |
| OpenDeck | A cut | Rounded to a whole number |

**Then your ears said no.** Our score is a guess of what an ear hears. In the first blind test, on a track of 124 BPM, the owner gave the 10 ms of the drawing 5 out of 5 and our 40 ms only 2. Before a kick, 40 ms is a third of a sixteenth note, and during that time two places of the track sound together. That blurs the rhythm, and our score doesn't know what a rhythm is.

**A second test on a song the owner knows gave the answer.** The same loop, with five lengths and no names on them. 5, 10 and 15 ms got 5 out of 5. 20 and 40 ms got 3. A track that just plays on, without any jump, got 4. So up to 15 ms the jump can't be heard at all, and the engine uses 10 ms. The numbers had the ending on the beat right, and the length wrong. So our score no longer decides how a loop sounds.

![A blind test: which loop is the smoothest?](loops.svg)

**A late press goes back in time.** Every press takes effect a few milliseconds after you made it, so Loop out is always late, even when you are on the beat. The engine calculates where the track would be if the loop had been on from the start, and blends to that place. The beat goes on as if nothing had happened.

**Exit has the same problem the other way round.** You press just before the end of the loop, and the engine has already jumped back. Then it blends forward again to what you were hearing.

**No drift.** At 127 BPM, one beat is 20,834.65 numbers. Round it to 20,835, and after 100 laps the loop is 35 numbers late. So each lap is a whole number, and the fraction is kept for the next one. After 100 laps we measured less than half a number.

**Two other models tried to break it, three times.** Most of what they found hides in the few milliseconds around the jump. In the last round, an Exit at the jump could make the next kick quieter. Now the way back takes only 5 ms, and that kick loses 0.7 dB, or 1.5 dB when Exit takes effect just after the jump. A Cue in the very last beat of a track could land 32 ms off, and doesn't any more. Then one of them played a whole hour by ear: 759 loops, each press up to 40 ms early or late. No beat was lost or doubled. One small limit stays for now: each loop that you leave can move the track by 0.01 ms.

### Step 3: tempo and key lock

How does the deck change the speed without changing the notes, and why is the first kick still sharp? It cuts the track into short pieces and moves them, but it copies the attack of a drum as it is.

**Without key lock, speed and pitch are one thing.** Bigger steps make the track faster and its notes higher.

**With key lock, the deck moves grains.** That is the usual name for the [short slices](#why-key-lock-is-different). To play faster, it lays them closer together. To play slower, it lays them further apart. Each grain is still read with normal steps, so the notes stay.

**A kick is too short for that.** Its attack lasts a few milliseconds and comes only once. Where two grains overlap, both can contain it, at two different places. Then you hear it twice, or it gets soft. So our machine looks for the sudden rise of a drum, copies the attack as it is, and stretches only what lasts.

![The same kick, with every piece treated the same, and with drums copied as they are](grains.svg)

**After Play, you hear the track itself first.** The grains need up to 60 ms to get ready. Until then the deck reads the track with normal steps, and then it blends to the stretched sound in 10 ms. So the first kick is whole, and Play is as quick as without key lock. The price: at +6%, the sound is 3 ms off its place after 50 ms. The blend takes that back.

**What we measured.** Our own machine and two free libraries took two exams. The second one was harder, with drums close together, rolls and dense mixes. All the music was calculated, and none of the three had met it before:

| | All faults together in the second exam (0 is perfect) |
|---|---|
| Our own | 11.0 |
| Bungee | 17.2 |
| Signalsmith Stretch | 23.0 |

**Then the owner listened.** Five songs that the owner knows, each in four versions without names. One version had no key lock at all. Every version got 23 or 24 of 25 points. So the ear found no winner, and the measures decide: we keep our own.

**One kick stays soft.** The owner heard it in our version, in a dense song at +8%, and the measures confirmed it. We repaired it, but the repair took held bass notes for kicks and put them out of tune. A wrong note is worse than a soft kick, so we took the repair out. The table is from just before that, and without the repair our total is slightly better. [All the numbers](../../engine/notes/03-key-lock-measures.md#the-second-exam) are in the note, also where the other two are better.

**Fast sound cards needed their own repair.** With 96,000 numbers per second or more, our machine looked back too short a time to see one whole wave of a low bass. So it bent that bass. Now it looks back equally far on every card. Only the very lowest notes, from 32 to 36 Hz, are still a little off.

### Step 4: the hand on the wheel

How can a finger that reports its place only every 10 ms make a smooth sound? The deck doesn't run after the last report. It follows an average of the last few milliseconds, a short time later.

**The wheel sends places, and never a speed.** Each report says how far the hand has gone since it touched the wheel, and when. That is a total. If one report is lost, the next one puts everything right, so no error can add up.

**Straight lines have corners.** Between two reports, nobody knows where the hand was. The simplest guess is a straight line. But at each report the line turns, so the speed jumps, and the volume of the deck jumps with it. You hear each jump as a small click, about a hundred times per second.

**An average has no corners.** So the sound follows the average of a short piece of those lines, 14 ms on a trackpad. The middle of that time counts most, and that matters. When every moment counted the same, a scratch still clicked at -46 dB. Now ordinary scratches stay below -80 dB, our limit for a click.

![The reports of a hand, the straight lines between them, and the average that the sound follows](hand.svg)

**The price is a delay.** On a trackpad, the sound comes 24 ms after the hand, on top of the delay of every press. With the 20 ms of our first version, the track stood still between two slow reports. On a wheel that reports every 1 ms, it will be less than 5 ms. The delay is the same for a slow hand and a fast one, so your hand can learn it.

**A hand that stands still is silent.** The volume follows the speed. Below 0.6 of the normal speed the sound gets softer, and at a standstill there is none. So it is also silent for an instant each time your hand turns around.

**A hand can let go while it moves.** If the track stopped at once, that would be one more corner. So the speed of the hand goes to zero over 20 ms. If the deck was playing, its own speed comes back meanwhile. At first we added the two. When you pushed along with the music and let go, the track ran at twice its speed for 25 ms, and you heard a chirp. Now the deck gives back only what the hand doesn't already have, and the rest as the hand's speed goes away. So a hand that moves with the music lets go without any change.

**After a hard push, a record goes on turning.** A real wheel does that by itself, and reports it. A finger that leaves a trackpad reports nothing more. So for the trackpad, a small program turns a disc with a weight and goes on sending reports. The engine doesn't know the difference. You can choose the weight, or switch the disc off. One fault stays: if your finger turns around and leaves within 10 ms, the disc can still go the old way, because the trackpad hasn't reported the turn yet.

The rules for all this are in [the plan](../../engine/SPEC.md#exact-rules-the-hand-on-the-wheel).

### Step 5: loop sizes, jumps, nudge and slip

How can a track jump, loop or stand still, and still be in time afterwards? The engine counts every jump in beats, and with slip on it also calculates where the track would be without you.

| Control | What it does |
|---|---|
| Halve, Double | Makes the loop half or twice as long. Its start never moves |
| Automatic loop | Turns on a loop of 4 beats, or another number, in one press |
| Beat jump | Jumps by a number of beats, forwards or backwards. A loop that is on moves along |
| Nudge | Moves the track a little with the edge of the wheel, to line up its kicks with another track |
| Slip | A switch. While it is on, the track runs on in secret during a loop, a scratch or a pause. At the end, you hear the place where it would have been |

![A loop, a scratch and a pause with slip on: the place that you hear, and the hidden place that goes on](slip.svg)

**The hard part of slip is the hidden place.** It has to follow every move of the tempo and every nudge, or the track comes back late. And one action can begin inside another. If you scratch during a loop, letting go brings you back into the loop. Exit then brings you to the hidden place.

**The hard part of a jump is the press after it.** Every press counts from what you heard. If you press Pause just after a jump, you may still have heard the old place. The engine would then stop there, and so undo the jump. So it remembers each jump and when you heard it.

**What we took from Mixxx and OpenDeck, and what we do differently.** We read both before we wrote our rules:

| | They | We |
|---|---|---|
| Halve, when the track is already past the new end | Mixxx goes back by whole loop lengths, with a cut. OpenDeck goes to the start, and loses the beat | Whole lengths too, with a blend of 5 ms |
| Automatic loop | OpenDeck starts on the beat before your press. Press a little early, and the loop is a whole beat early. Mixxx had to repair that | The nearest beat, as Mixxx does today. The track can play into the loop |
| Beat jump | OpenDeck once took the place from the screen, and landed about 23 ms off. Now it sends a distance | A distance too |
| Nudge | In Mixxx, its strength depends on the sound card's blocks. In OpenDeck, a slow push moves the track more | The same turn, the same distance. A quarter turn is 22 ms |
| Slip, when the tempo moves meanwhile | Mixxx keeps the old speed. A move of 1% during four beats brings the track back 19 ms off | The hidden place follows the tempo |

The milliseconds of the other two are calculated from their code, or come from their own notes. [Our note](../../engine/notes/05-loops-jumps-slip-nudge.md) has the sources. Where the manual of the CDJ-3000 says what happens, we do the same: Pause works with slip, and a new track switches slip off.

**What we measured.** Two decks again got the same random presses, and had to agree: 80,000 scripts with jumps, and 20,000 with slip. The first attack on it found nothing wrong in slip, and five faults in the rest. Two of them were clicks with key lock. All are repaired, except one small click that we accept: it comes when you press Play in the middle of a nudge. The second attack found nothing serious. It did find kicks that were a few milliseconds off around very short loops with key lock, and that is repaired too.

**What stays imperfect.** With key lock on, a nudge may click a little louder than our limit of -80 dB. [The exact limits](../../engine/SPEC.md#how-we-measure) are in the plan. And if you leave a slip loop in the middle of a bar, the track is in time, but it can still sound jerky. Only your ear can judge that. The 22 ms of the nudge are also a first guess for your hand. With key lock on, the laps of a loop of 1/16 or 1/32 of a beat can be up to 15 ms off. After Double or Exit, the next kick is in time again.

**The beats come by themselves now.** Loops and jumps need to know where the beats are. The test window finds the tempo, the beats and the first beat of each bar when you load a track. New beats come onto the deck at once, also while it plays, and the place, the cue point and the loop stay. [The note](../../engine/notes/06-beat-finder.md) says how well it works and where it fails. How it works is the subject of chapter 3.

**Try it on a Mac.** The newest version on [the releases page](https://github.com/eliott2525/dj-decks/releases) has all five steps, with one command to download and start it. The window shows the keys.

### Step 6: faster and lighter

Can the engine do its work in less time, without changing the sound? Yes. An average block now takes 40% less time, and the slowest one 35% less. Every number of the sound is still exactly the same.

**Why it matters.** A block of 256 frames lasts 5.3 ms. If the deck needs longer than that to calculate the next one, you hear a hole. The server here is fast. The Raspberry Pi 5 is slower, and one day it must also draw the waveform. So the time that we save is room for the Pi.

**First we built a way to measure.** [`deck-play`](../../engine/play/README.md) plays a track without a window. It presses the buttons from a script, always at the same moments, and times every block. It also adds up all the numbers of the sound into one short code. Two versions with the same code made the same sound, to the last digit. We kept the engine as it was before this step, so that the same tool can play both.

| What the deck does | Average block, before | Now | Slowest block, before | Now |
|---|---|---|---|---|
| Play | 8 | 6 | 12 | 10 |
| Key lock | 105 | 59 | 223 | 139 |
| Scratch | 55 | 51 | 82 | 75 |
| Nudge, with key lock and a loop | 160 | 85 | 361 | 197 |
| All of it together | 146 | 86 | 627 | 407 |

Times are in millionths of a second (µs), on the server. A block lasts 5,333 of them. [The record of step 6](../../engine/notes/08-step-6-measures.md) has all the numbers, how sure they are, and how to measure them again.

**Where the time went:**

- **Key lock** needs the most. For each piece of sound, it splits the music into about 2,000 narrow bands of pitch, moves each band, and puts them together again. The old code did that splitting one number at a time. Now one instruction works on four numbers. This is called **SIMD**: one instruction, several numbers at once. One piece takes about half the time.
- **Work that was done for each frame, but needed only once.** Where is the end of the track? Which filter fits this tempo? How fast is the edge of the wheel turning? The deck asked that 48,000 times a second, and the last one even three times as often. Now it asks as rarely as it can.
- **Numbers that were too wide.** The deck calculated places with numbers of 128 bits, which a processor has to put together from two halves. Half of that is nearly always enough, and the deck knows when it isn't.
- **Looking for a jump that is far away.** While you nudge, the deck asked for each frame where the next jump of the loop is. Now it first checks whether the jump can be near at all.

**What we tried and didn't keep.** The original won here:

| We tried | What it gave | Why not |
|---|---|---|
| Four other settings of the compiler | From 5% faster to 3% slower, differently for each case | No gain that comes back everywhere |
| A program for newer Intel processors only | 8 to 22% faster | It does nothing for the Pi |
| A faster way to read AAC files (`opt-simd`) | 15 to 21% faster, and only for AAC | It changes the last digits of the sound. A track of 5 minutes already loads in 0.4 seconds |
| Less memory | Nothing | The engine asks for 9.3 MB before it plays, and for none while it plays. The limit is 20 MB |

**How long does a change take to build?** After a change of one line, the version for development is ready in 1.5 to 3.1 seconds, and the fast one in 8.5 to 11.9 seconds. From nothing it takes 22 and 13 seconds. So Rust does use again what it has already built.

**What the attacks found.** We changed the parts of the engine that everything depends on, so someone who didn't build them compared the old and the new one with 428,000 random scripts. The sound was the same each time, except on a pretend card with an impossible rate of 50 Hz. There it showed a mistake that was already in the old engine: a wheel without any smoothing could lead the track to a wrong place. That is repaired. The tool was attacked as well, and there the finds were serious. In three cases it said that nothing was late when something was. The second attack found that the comparison could measure the wrong program, when someone built the engine at the same moment. All of that is repaired.

**Does it keep up in real time?** For the table, the tool played as fast as it could. Then it had to wait for a real clock and make each block at its own moment, while other programs kept the processor busy. There was no sound card yet.

- The server played for 30 minutes, in three parts. No block was late.
- Four shared ARM machines at GitHub played for 58 minutes with each engine. Linux let the sound go before all other programs, which is called a **real-time priority**. No block was late with either engine. The slowest one took 600 µs with the old engine and 470 µs with the new one.
- Without that priority, a machine at GitHub had 6 late blocks in 30 minutes. In five of them our work was done in 0.2 ms, but Linux woke the program too late. The sixth took too long, once, in a part of the script that it played about 16 times.

So on the Pi, the sound needs that priority. The tool asks for it, and its report says whether it got it.

**What we don't know yet.** Nobody has played this on a Raspberry Pi 5. But on two kinds of shared ARM machines at GitHub, a server and a Mac, the new version needed about 30% less time, and made the same sound as the old one to the last digit. [The commands](../../engine/play/README.md#two-versions-on-a-raspberry-pi-5) that compare both versions there are ready, with a real sound card and 30 minutes of playing. That is part of chapter 5.

## The 30-minute test

**Passed on 2026-12-25.** After 30 minutes of playback on the owner’s Mac, the engine showed **0 late blocks** and the Mac showed **0 overloads**.

Next comes [the music library](../03-the-music-library/README.md).
