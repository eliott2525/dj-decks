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
| 2026-12-22 | Key lock starts on each time the player starts. A dedicated button turns it off and back on | The notes should usually stay in tune when the tempo changes. Sometimes the DJ wants the pitch to follow the speed |
| 2026-12-22 | The jump of a loop is a blend of 40 ms that ends on the beat | On ten pieces of music it scores 3.62 against 5.39 for the 10 ms of the drawing (lower is smoother), and the kick on the beat stays whole. The score is our own guess of what the ear hears, so a blind test still decides |
| 2026-12-22 | A paused deck that stands on the first frame of the next lap is at the start of the loop, and a paused deck goes back into a loop that the real end of the track cuts | The test writer found that the rules could be read in two ways there. This way, Play never does nothing while a loop is on, and never blends over the first kick |
| 2026-12-22 | Key lock is our own code, as long as the owner's blind test doesn't say otherwise | Three candidates took [the same exam](engine/notes/03-key-lock-measures.md) with three sets of sounds that nobody had seen. 0 is perfect: ours 9.4, Signalsmith Stretch 14.6, Bungee 14.8. Ours keeps the kicks sharpest and doesn't turn the bass at a kick |
| 2026-12-22 | With key lock, a Loop out or an Exit changes the sound only at the jump, and not at the press | The first way went to natural reading at once and came back to the stretched sound about 60 ms later. For a Loop out 45 to 64 ms before the jump, that return lay on the first kick and made it up to 18 dB softer. A second blend there also clicked |
| 2026-12-22 | Our own key lock must repair seven faults and take a harder exam, together with the other two candidates | A reviewer found that a bass goes up to 69 cents out of tune under 16th hats, that close drums lose their attack, and that a card at 192 kHz takes 73% of the time. The first exam had no close drums and no fast card, so it couldn't see that |
| 2026-12-22 | An Exit during the blend turns back at once, and doesn't wait for its end | Pressed 40 ms before the beat, the old way made the kick on that beat 15 dB softer. DJs press right on the beat, so this happens often |
| 2026-12-22 | With Quantize on, a loop that has no room for a whole beat before the end of the track isn't made | It would be shorter than a beat, so the deck would leave the beat of the other one |
| 2026-12-22 | With key lock, an Exit during the blend of a jump keeps the grain machine that already plays the lap to go back to | A new natural sound would also be right, but it means two more blends between ways of reading, and here none is needed |
| 2026-12-22 | 40 ms is no longer final. The length of the blend becomes a setting, and the owner chooses it by ear between 5 and 40 ms | In a blind test on a track of 124 BPM, the owner gave the 10 ms of the drawing 5 out of 5, no jump 4 and our 40 ms 2. 40 ms is a third of a sixteenth note there, and it blurs the rhythm. Our score had said the opposite, so it no longer decides |
| 2026-12-22 | The blend at the jump of a loop lasts 10 ms. The window can still change it, from 5 to 40 ms | In a second blind test, a loop of four beats from a song that the owner knows, 5, 10 and 15 ms got 5 out of 5, no jump 4, and 20 and 40 ms 3. 10 ms also won the first test, and lies in the middle of the good ones. One target changes with it: when a loop has a fraction of a number in its length, what is left of a kick inside the blend may be -45 dB instead of -50. It measures -49 dB, because the same half number of difference now goes by in a shorter time |
| 2026-12-22 | The blind test doesn't choose the key lock, so the measures do | The owner rated five songs he knows: Signalsmith 24 of 25, no key lock 24, Bungee 23, ours 23. That is a tie. He heard one soft kick in ours, at +8% on a dense track, and it is there when measured. Ours stays if it wins the second, harder exam after that repair |
| 2026-12-22 | We accept small limits in rare loop cases | An Exit in the last 5 ms before a jump takes at most 1.5 dB from the next kick, because a faster way back would click. The time and beat limits hold for files of 44.1 to 192 kHz. If the end of a file becomes known in the middle of a loop, a blend that has begun goes on as planned |
| 2026-12-22 | With quantize on, a loop always lasts whole beats | The second attack looped an intro from the first frame of the file, which was not on a beat. The end went to a beat, so the loop lasted 4.6 beats and left the other deck. Now the length is counted in beats, wherever the start is |
| 2026-12-22 | The way back after a late Exit lasts 5 ms, whatever length is set for the loop. The rest of a fraction is dropped when a loop ends | The kick after the loop may already have begun, and every millisecond of a blend takes something from it. The rest is at most 0.01 ms for each loop: after 2,000 loops in one track without a stop, an attack measured 15 ms. Nobody makes that many |
| 2026-12-22 | More than 2 Opus 5.6 agents may work on a step of the engine | The owner said so while steps 2 to 4 were being built at the same time. The other limits stay |
| 2026-12-22 | Our own key lock stays, and the two other candidates leave the repo | It won the harder exam too, on three sets of sounds that nobody had seen. 0 is perfect: ours 11.0, Bungee 17.2, Signalsmith 23.0. It is best on rolls and needs the least time. The others are better on kicks in a dense mix, so that gets one more round of repairs |
| 2026-12-22 | For now, only Opus 5.6 agents work on the engine, also as attackers | The owner asked for it. Nobody attacks what they built themselves |
| 2026-12-22 | While working, agents run [`engine/quick-test.sh`](engine/quick-test.sh), which leaves out the two slow groups that check our own test tools. Every test still runs before a merge and on GitHub | One full run took 24 minutes on the shared server, and the two files that hold these groups took almost half of it |
| 2026-12-22 | The full test run is on GitHub's machines, with [`engine/github-test.sh`](engine/github-test.sh), also for work in progress | They are free for a public repo and many run at the same time. Ours took 24 minutes for one run, got too hot, and let everyone wait |
| 2026-12-22 | Held pads count 10% in [the exam for key lock](engine/notes/03-key-lock-measures.md#the-second-exam) | A repair for kicks put long chords out of tune, and the exam didn't ask about them. Close drums, notes under drums, rolls and voice gave the points |
| 2026-12-22 | A repair of our key lock must keep every limit for held pads that the machine keeps today, whatever its total is | The repair that bent long chords still had a better total than the machine without it |
| 2026-12-22 | Our key lock lets a kick in a very dense mix be a bit soft, and keeps basses and chords in tune | The repair for such kicks took a held bass for a kick, and put it up to 71 cents out of tune. Two better detectors were tried, and each one bent other notes. [The numbers](engine/notes/03-key-lock-measures.md#with-held-pads-and-without-the-kick-repair) |
| 2026-12-22 | We build and test the Mac app only on Apple Silicon | Building a second copy for Intel took time on every release and we only need the Apple Silicon version |
| 2026-12-22 | [Mac checks](engine/SPEC.md#how-we-measure) depend on whether an engine pull request is a draft. We reuse compiled Rust dependencies and record how long each job takes | Waiting for four Macs and building the same libraries on each delayed feedback. The full suite still runs before merging |
| 2026-12-23 | Steps 1 and 2 of the engine are merged, before the 30 minutes of play without a break | The owner tried the Mac window and found it really good, and let the coordinator merge what is good. All tests pass, and three rounds of attacks ended without a serious fault. The long play test still has to be done |

## Still open

| Question | Decided in chapter |
|---|---|
| Which light beat finder runs on the player? | 3 |
| Which screen, and what size? | 4 and 5 |
| Which sound card? | 5 |
| Which chip reads the buttons? | 6 |
| Buy, salvage or build the wheel? | 7 |
| Where do Cue and Play go? | 8 |
| Which computer runs the mixer, and which cables carry the sound? | 10 |
| Can both players share one USB stick? | 11 |
| How much do we want to spend in total? | 5, before the first purchase |

## Replaced

Nothing yet.
