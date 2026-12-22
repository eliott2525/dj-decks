# Decisions

One line per choice. If we change our mind, the old line moves to "Replaced" with the reason.

## Decided

| Date | We chose | Because |
|---|---|---|
| 2026-12-19 | Two standalone players and a separate mixer | You play on instruments, with the laptop put away |
| 2026-12-20 | A digital mixer with its own computer | If one player freezes, the other keeps playing through the mixer |
| 2026-12-20 | A USB-A and a USB-C port for music on each player, separate from power | Any stick works, and nobody unplugs the power by mistake |
| 2026-12-21 | A Raspberry Pi 5 with 4 GB of memory in each player | It is powerful enough on paper and the best supported of the 15 boards we compared. We test one before buying a second |
| 2026-12-21 | Music stays on the USB stick | It works like a CDJ. The playing track is held in memory |
| 2026-12-21 | Fewer buttons than a CDJ-3000 | Most of them were never used. Searching and getting back to the waveform must be easier |
| 2026-12-21 | The sound never waits for the screen, the search or the USB stick | A slow search must not cut the music |
| 2026-12-21 | One working player first. The second player, the mixer box and the metal case come later | Mistakes are cheaper to fix on one ugly box |
| 2026-12-21 | Open source, MIT licence | Anyone can reuse it, and it can still be combined with Mixxx code if we need that |
| 2026-12-21 | Loops with quantize are essential, with their own buttons on the player. Hot cues are left out of version 1 | Loops are the function the owner relies on most, and both ends must land on a beat. Hot cues are not used |
| 2026-12-21 | Correct beat lines and a correct first beat matter more than any other result of the analysis | A wrong first beat is the worst fault to discover while mixing |
| 2026-12-21 | [Beat This!](https://github.com/CPJKU/beat_this) is the first beat finder we try, followed by our own step that lines the beats up on the kick | It is open source and finds the first beat. On 9 songs with a steady tempo it found one steady grid each, but its raw beats were up to 21 ms off the kick. Chapter 3 tests it on full tracks, chapter 5 on the Raspberry Pi |
| 2026-12-21 | Key lock and scratching with the wheel are in version 1. Sync comes later | The owner wants both on the player. The sound engine has to handle them from chapter 2, and the wheel has to feel a hand on it in chapter 7 |
| 2026-12-21 | The mixer has a filter and effects (echo, reverb) in version 1 | The owner wants both on the mixer |
| 2026-12-21 | No crossfader in version 1 | The owner has no strong wish for one, and the two channel sliders already do a transition |
| 2026-12-21 | Tracks are prepared in our own Mac app: BPM, beat lines, first beat and waveform. The results go on the USB stick with the music | Beat This! takes about 7 seconds for a 7-minute track on a MacBook Pro M4 (scaled from published figures), against 1 to 3 minutes estimated on a Raspberry Pi 5. Mistakes can be fixed at home, before playing |
| 2026-12-21 | For a track that was never prepared, the player finds the tempo and the beat lines, and leaves the first beat to you | Loops only need the beat lines. Beat This! can't skip the first beat to save time: it finds beats and first beats in the same calculation |
| 2026-12-21 | A loop must sound smooth even when Loop out is pressed a little off the beat, as on a CDJ. The owner judges it by ear, on real tracks, with the real engine | The owner relies on loops. The drawing in chapter 2 no longer clicks in our measurements, but to the owner it still isn't really smooth |
| 2026-12-21 | We write our own sound engine, in Rust. We study how Mixxx solves each problem, without copying its code | We can tune the loops until the owner likes them, understand every part and keep the MIT licence. If it can't pass the chapter 2 test, we start from [OpenDeck](https://github.com/audiodestrukt/freedj-3000), which already runs on a Raspberry Pi 5 |
| 2026-12-21 | The engine is built in steps by a team of AI agents, in the `engine/` folder of this repo. One model coordinates, others build, write tests and try to break it. The plan is [engine/SPEC.md](engine/SPEC.md) | Tests written by another model don't repeat the builder's mistakes. Code, decisions and lessons stay in one place |
| 2026-12-21 | At most 2 Opus 5.6, 2 Astra 6.3 and 5 Gemini Neon agents for a whole step of the engine, reviewers included, plus up to 3 readers. The same reviewers come back for the next rounds | "As many as there are jobs" was too big a team. Most jobs are well defined, and a second company's model matters most when trying to break the code |
| 2026-12-21 | Before each step of the engine, up to three models from different companies read how Mixxx and OpenDeck do it, and we write down what we take, adapt or leave. No code crosses over | They already met these problems. But neither is right by default, and both are GPL while ours is MIT |
| 2026-12-21 | Every change of the engine is also tested on an ARM Linux machine at GitHub | The Raspberry Pi 5 has the same kind of processor. Its real speed waits for a real one |
| 2026-12-22 | A jump may add at most -80 dB above 3 kHz on our low notes. The second limit, 6 dB above the same track without a jump, now only counts for real music | On our low notes, no jump measures -129 dB, so the second limit asked for -123 dB and refused smooth blends that nobody can hear |
| 2026-12-22 | What Play, Pause, Cue and loading do is written down as [26 exact rules](engine/SPEC.md), before any code | Builders and test writers never see each other's work, so they need the same words. Two reviewers found about 25 unclear points while they were still cheap to fix |
| 2026-12-22 | A start rises during the 2 ms before the cue point, and a stop falls in 10 ms | The first kick keeps its attack, and a start in the middle of a note adds nothing above -90 dB. It costs 2 ms |
| 2026-12-22 | Every press waits the same time: the card's delay, one block, and 3 ms. Pausing goes back to what you were hearing when you pressed | The hand gets used to a delay that is always the same. One that changes makes tight cueing impossible |
| 2026-12-22 | A new track stops at its very beginning, not at its first sound | It is the simplest honest place to start. A CDJ can jump to the first sound (Auto Cue): we look at it again when the player reads prepared tracks |
| 2026-12-22 | The engine in real time is a part of its own, `live`, between the window and the sound card | It can be tested with a pretend card and a pretend clock, without a Mac. The final player will use the same part |
| 2026-12-22 | After a change of sound card, a playing track goes on from the nearest whole number of its list | Between two numbers, every number after it would be calculated instead of copied, and the highest notes lost half a decibel until the next pause |
| 2026-12-22 | Numbers in a track below -400 dB become 0 | Nobody can hear them, and a processor needs up to 40 times longer for them. The end of a fade-out made our engine late |
| 2026-12-22 | "No false note" counts up to 20 kHz, and notes up to 20 kHz keep their loudness within 0.1 dB | The highest note that a young ear hears is about 20 kHz. Being perfect above it would double the work for nothing |
| 2026-12-22 | Eight stops within one block must keep the time target only on a card of 44.1 or 48 kHz | On a 192 kHz card a block lasts 1.3 ms, and no hand stops a track eight times in that |
| 2026-12-22 | When the start of an MP3 is damaged, everything after it moves by one packet (about 24 ms), and we leave it so | Our own app finds the beats with the same decoder, so both move together. It would only matter with beats from another program |
| 2026-12-22 | We count late blocks with the times of the sound card too, and show the Mac's own count next to ours | A block can be made fast and still come too late, when the computer wakes the engine up late. Then the time it took says nothing |
| 2026-12-22 | Steps 2, 3 and 4 of the engine are built before the owner has tried step 1. Each has its own pull request on top of the one before, and none is merged before their try | The owner can't test right now, and asked us to go on. A fault found later in step 1 costs a little more to repair, and nothing untried reaches `main` |
| 2026-12-22 | What loops do is written down as [13 more exact rules](engine/SPEC.md#exact-rules-loops) | Same reason as for Play and Cue: builders and test writers never see each other's work |
| 2026-12-22 | Loop out and Exit are two presses for the engine, and Exit forgets the start of the loop | A contact that bounces would turn the loop on and off again. A Loop out by mistake, minutes later, would throw the track back |
| 2026-12-22 | If Exit comes just before the end of the loop and the engine has already jumped, it jumps forward again | What the owner heard is the reference: they pressed before the end, so the track goes on past it |
| 2026-12-22 | A move of the tempo takes 10 ms, in a straight line | At once, a jump over the whole slider clicks at -43 dB. Over 10 ms it is -97 dB, calculated on a pure note. Nobody feels 10 ms on a slider |
| 2026-12-22 | With key lock, each start plays the track itself first, and the stretched sound takes over within 70 ms | The first kick is untouched, and Play stays as quick as without key lock. The price is a place that is up to 3 ms off at +6%, for that moment only |
| 2026-12-22 | Three key lock machines are built and compared before we choose: Bungee, Signalsmith and our own | On paper each has one weak point, and only a measure on the same music can tell which one matters |
| 2026-12-22 | The jump of a loop is a blend of 40 ms that ends on the beat | On ten pieces of music it scores 3.62 against 5.39 for the 10 ms of the drawing (lower is smoother), and the kick on the beat stays whole. The score is our own guess of what the ear hears, so a blind test still decides |
| 2026-12-22 | A paused deck that stands on the first frame of the next lap is at the start of the loop, and a paused deck goes back into a loop that the real end of the track cuts | The test writer found that the rules could be read in two ways there. This way, Play never does nothing while a loop is on, and never blends over the first kick |
| 2026-12-22 | Under the hand, the sound follows the path of the hand a fixed moment later. It doesn't run after its last position | Between two reports, a sound that runs after the last one speeds up and slows down. Calculated on a trackpad, its pitch wobbles by more than an octave. On the path it wobbles by 8 cents |
| 2026-12-22 | The wheel target "at most 10 ms" becomes two: a delay that never changes, and a place that is right | A trackpad reports every 8 to 16 ms, so nothing can follow it within 10 ms. A real wheel can report every 1 ms, and there the delay is at most 5 ms |
| 2026-12-22 | A loop doesn't repeat while the hand moves the track. It is looked at once, when the hand lets go | A hand that pulls back the first kick wants to hear what is before it, as on a record. Letting go just before the start then plays into the loop. If a CDJ does it differently and the owner prefers that, it is a small change |
| 2026-12-22 | Under the hand, the volume falls with the speed below 0.6 of normal speed. Touch and release take 10 ms | A hand that trembles on the spot clicked at -63 dB with a shorter fall, and does at -83 dB now. A record also gets quieter as it turns slower. With this fall, a touch of 10 ms stays at -89 dB, so there is no need for a slower one. The owner's hand still has to say if it feels right |
| 2026-12-22 | The hand's path, the touch and the release change the speed along a curve without corners | With straight lines, a scratch on a trackpad clicked at -46 dB, calculated on a low note, and the report found it in the real deck. With the curve it is about -100 dB on a trackpad and -82 dB or lower on a wheel. The delay stays the same |
| 2026-12-22 | The test hand for clicks takes at least 12 ms to turn around | A turn in no time clicks at -56 dB on a wheel and -75 dB on a trackpad, because the volume falls to 0 and comes back within 1.3 ms. No hand can do that. At 12 ms it is -85 dB. The other way out was a volume that falls sooner, and it makes slow movements quieter. We check the 12 ms with the owner's own movements on his trackpad |
| 2026-12-22 | A hand that lets go while it moves comes to rest over 20 ms | On a wheel it stopped within 6 ms while the deck started again, and that clicked at -63 dB on a low note. With 20 ms it is about -85 dB, calculated. The track lands about 9 ms of music further after a normal backwards pull. A hand that stops first and then lets go stays exact |
| 2026-12-22 | With a trackpad, the sound comes 24 ms after the hand, and no longer 20 | A trackpad may report only every 16.7 ms. We waited 12 ms for the next report, so with slow reports the track stood still between them and was up to 2.5 ms off its place. Now it waits 17 ms and smooths over 14. Smoothing over 10 would save 2 ms, but one lost report then clicks at -66 dB, and with 14 at -75. A real wheel stays below 5 ms |
| 2026-12-22 | A release right after the quickest scratches on a trackpad may click at up to -70 dB, and no longer -75 | We measured -71 dB. Getting to -75 takes 2 ms more delay on every movement, for 6 turns a second at twice the normal speed. The trackpad is only for a first feel: the real wheel keeps its own numbers |
| 2026-12-22 | Key lock is our own code, as long as the owner's blind test doesn't say otherwise | Three candidates took [the same exam](engine/notes/03-key-lock-measures.md) with three sets of sounds that nobody had seen. 0 is perfect: ours 9.4, Signalsmith Stretch 14.6, Bungee 14.8. Ours keeps the kicks sharpest and doesn't turn the bass at a kick |
| 2026-12-22 | Version 1 also gets halving and doubling a loop, automatic loop, beat jump, slip and the musical key. Hot cues stay out | The owner relies on loops, and these are what other players have and ours didn't. They still don't use hot cues |
| 2026-12-22 | A new step 5 of the engine builds them, together with the nudge of the wheel. It starts now, before the owner has tried the steps before. Making it faster becomes step 6 | Nudge was in version 1 from the start, and the plan had forgotten it. Without sync it is how two tracks are lined up. Slip comes last in the step, because it touches loops, scratching and jumps |
| 2026-12-22 | The musical key belongs to chapter 3 | The Mac app finds it when it prepares a track. The engine doesn't need it |
| 2026-12-22 | Every agent of step 5 is Opus 5.6 | The owner asked for it |
| 2026-12-22 | What loop sizes, beat jump, nudge and slip do is written down as [24 more exact rules](engine/SPEC.md#exact-rules-loop-sizes-beat-jump-nudge-and-slip) | Three agents read the CDJ-3000 manual, Mixxx and OpenDeck first: [the note](engine/notes/05-loops-jumps-slip-nudge.md). Where the CDJ manual says what happens, we do the same |
| 2026-12-22 | Every jump is a distance in beats, worked out by the engine. The sound follows in 5 ms, and a press counts it from the moment the owner pressed | OpenDeck once took the place from the screen and landed 23 ms off. And with the old rule, Pause just after a jump would have undone it |
| 2026-12-22 | A loop that is halved goes back by whole new lengths, at once. Its start never moves | Going back to the start, as OpenDeck does, loses the beat. A blend of 5 ms hides the seam, where Mixxx cuts |
| 2026-12-22 | An automatic loop starts on the nearest beat, never moves the cue point, and gets smaller when the track is almost over | Taking the beat before started it a whole beat early for whoever presses just before the kick: Mixxx had to repair that. Cut at the end of the track, it would be out of time |
| 2026-12-22 | A nudge with the edge of the wheel is a distance. A quarter turn moves the track by 22 ms, fast or slow | DJs compare two wheels by turning both by the same angle. In Mixxx the result changes with the sound card's blocks, and in OpenDeck a slower push moves the track more. The 22 ms are a first value for the owner's hand |
| 2026-12-22 | With slip on, the engine always calculates where the track would be, with the tempo and the nudges | Mixxx keeps the old speed: a move of 1% during four beats brings the track back 19 ms off (calculated) |
| 2026-12-22 | Slip works for loops, scratches and Pause, and a new track switches it off | As the CDJ-3000 does |
| 2026-12-22 | While working, agents run [`engine/quick-test.sh`](engine/quick-test.sh), which leaves out the two slow groups that check our own test tools. Every test still runs before a merge and on GitHub | One full run took 24 minutes on the shared server, and the two files that hold these groups took almost half of it |

## Still open

| Question | Decided in chapter |
|---|---|
| Which light beat finder runs on the player? | 3 |
| Which screen, and what size? | 4 and 5 |
| Which sound card? | 5 |
| Which chip reads the buttons? | 6 |
| Buy, salvage or build the wheel? | 7 |
| Where do Cue and Play go? | 8 |
| Loop sizes: a knob that turns and pushes, or Loop in and Loop out that halve and double during a loop? | 8 |
| Does Exit, pressed again, go back into the loop, as on a CDJ? | 2, after the owner has tried step 5 |
| Which computer runs the mixer, and which cables carry the sound? | 10 |
| Can both players share one USB stick? | 11 |
| How much do we want to spend in total? | 5, before the first purchase |

## Replaced

Nothing yet.
