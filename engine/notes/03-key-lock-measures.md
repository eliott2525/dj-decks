# How we measure key lock

This note says what each line of `stretch_lab` means for the ear, and how far to trust it. Run it in `engine/`:

`cargo run --release -p deck-bench --example stretch_lab` (add `--exam SEED`, `--fast`, `--all`, `--hour`, `--only NAME` or `--clips FOLDER`)

## The idea

Every test sound is a formula, so we can write it **directly at the new tempo**: the notes keep their pitch, and beats, fades and vibrato follow the tempo. That is what a perfect key lock gives, and each candidate is compared with it. Three more columns show what the numbers mean: `simple` (plain windows that overlap), `no key lock` (a record) and `perfect` (written directly, but with notes turned and drums that keep their length, which nobody hears).

## The exam

`--exam SEED` uses the same measures and limits on other sounds: other notes, keys, bass lines, kicks, drum patterns, voices, tempos and loops. The whole number after it chooses all of them, so a seed that nobody has used gives sounds that nobody has heard. With `--only NAME` it takes about a minute. A mix may keep the length of its drums or not, and the nearer one counts. The scores of two seeds differ a bit, so compare candidates on the same seed. An exam score is not on the same scale as the fixed set.

## The second exam

`cargo run --release -p deck-bench --example key_lock_exam -- --seed N` (add `--only NAME`, `--small`, `--skip-time`, `--at-most N`, `--cases NAME` or `--check`)

GitHub runs a small version of it on every change of the engine, and fails when our machine gets worse than 8.7 points: `--seed 11 --small --only own --skip-time --at-most 8.7`. It has 6.3 today. A small score isn't on the same scale as a full one.

**To add a machine,** make a crate that implements `deck_core::Stretch`, and name it in `bench/Cargo.toml`. Then add one line to `PLAYERS` in `bench/examples/key_lock_exam.rs`.

It asks what the first exam doesn't hear. A seed chooses all songs, tempos and sounds, and each perfect version is drawn directly at the new tempo, also while the tempo moves. The limits, and why a DJ hears what is above them, are in `second/lines.rs`.

| Part | Counts | What it plays | What it measures |
|---|---|---|---|
| Drums close together | 15% | 2 or 3 hits, 5 to 40 ms apart | Each attack: is it there, when, how loud |
| Rolls | 8% | 16ths up to 64ths over a held bass or pad | The same, and the pitch and level of the note |
| Notes under drums | 15% | A bass and chords that change under kicks and hats at random places, some notes with a kick | Pitch after 100 ms and before, how soon a bass is in tune, level |
| Voice | 8% | A note that slides and trembles, with breath and S, alone and in a mix | Pitch and level against the known slide, each S, the breath |
| Left and right | 7% | Notes on one side, wide notes, drums on one side | What leaks, turns or gets louder on one side |
| Loud mixes | 11% | A full mix, limited | Highest peak, loudness of each beat, distance to perfect |
| Tempo that moves | 7% | A beat with bass and chords, while the tempo goes slowly up and down | Attacks and notes |
| Kicks in a dense mix | 12% | Kick, bass, wide chords and hats, limited hard, once in stereo and once in mono | How far each kick rises above the 20 ms before it at 60 to 120 and 120 to 300 Hz, and its level, also below 60 Hz. Too loud is as wrong as too soft |
| Held pads | 10% | Chords with 10 to 14 overtones, held for 2 s or more, first alone and then over soft kicks, once in stereo and once in mono | Each overtone by itself, 0.3 s at a time: how far its pitch is off, and how far its level is from its own middle |
| Time and memory | 7% | | The slowest block of 64 and 256 frames at 44.1, 48, 96 and 192 kHz, and bytes |

A score is 0 when every line is within its limit, and 100 when every line is as bad as it can get. Tempos up to 8% count three times as much as those up to 16%.

**Held pads came last,** after the first results. A repair for kicks took long chords for kicks and put them out of tune, and no part asked about that. Their 10 points come from drums close together (3), notes under drums (3), rolls (2) and voice (2). The limits are the same as for a held note under a roll, 5 cents and 1.5 dB, and were set before any machine played the pads.

**The total isn't enough to judge a repair.** The repair that was taken out breaks 2 to 5 limits of the pads that our machine keeps, but it gets only 0.5 to 1.5 points more in that part. Its kicks are better and it is faster on fast cards, so its total is still 0.2 to 0.6 points lower. So a repair must also keep every limit of the pads that the machine before it kept.

**Is the exam right?** Perfect versions with other phases, other noise and other drum tails pass every line on all seeds that we worked with, but not on every new one: see the last point of the result. So do seven changes that nobody hears, such as kicks that are 0.8 ms late. Each of the 52 planted faults fails on its own line. `--check` shows this for any seed, and `stretch_second_exam` tests it.

**Where to be careful:** a bass under a kick is known only by its overtones, so its pitch is less sure there. A wave that jumps at a drum counts as a wrong pitch for as long as the jump is in view. A song drawn from formulas is thinner than a real track.

### Result, 22 December 2026

Three seeds that nobody had used: 9205, 6167 and 7011. Our machine is the one with the repaired kicks. Lower is better, and each number is the mean of the three seeds. The held pads were not in the exam yet, so this table has the old weights: 18% for drums close together and for notes under drums, 10% for rolls and for voice.

| Part | Own | Bungee | Signalsmith | No key lock |
|---|---|---|---|---|
| Drums close together | 1.0 | 2.5 | 0.5 | 0.0 |
| Rolls | **1.6** | 37.0 | 18.7 | 25.0 |
| Notes under drums | **36.8** | 42.9 | 82.8 | 82.5 |
| Voice | 0.0 | 0.0 | 0.0 | 56.9 |
| Left and right | 0.0 | 0.0 | 0.0 | 0.0 |
| Loud mixes | 24.2 | 27.0 | **21.5** | 7.0 |
| Tempo that moves | **3.4** | 6.6 | 21.8 | 20.7 |
| Kicks in a dense mix | 2.9 | **0.0** | **0.0** | 0.0 |
| Time and memory | **10.8** | 26.5 | 33.0 | 0.0 |
| **All together** | **11.0** | 17.2 | 23.0 | 25.3 |
| Each seed | 11.2, 11.8, 10.0 | 17.9, 16.7, 16.9 | 22.5, 23.5, 23.1 | 25.5, 25.4, 24.9 |

- **Our machine keeps its place.** It leads on each seed, by 4.9 to 6.9 points. Rolls and time make most of that lead. Without these two parts it is 0.4 to 2.9 points.
- **Bungee is better** at kicks in a dense mix, and at the pitch of notes on 96 and 192 kHz cards. There, our machine bends a bass even without drums: 1 of 10 notes is 37 cents off or more, and with Bungee 1 of 10 is 3 to 5 cents off or more. At 44.1 and 48 kHz ours is the better one.
- **Bungee is also faster** on normal cards: 12% of a block of 64 frames against 17%. On fast cards it needs up to 221%, and ours 21%.
- **Signalsmith is a bit better** in loud mixes, and equal to ours with drums that come close together.
- **No machine passes** the pitch of notes under drums, or the highest peak: 3 to 5 dB above the track.
- **One measure is weak: "one kick rises less or more".** It takes the worst single kick of a dense mix. On seed 6167 even a perfect sound broke its limit of 5 dB, with 5.3 dB in stereo and 6.9 dB in mono. So don't judge a machine by that line alone. Without the whole part, our machine still leads by 6.1 to 8.3 points.

### With held pads, and without the kick repair

Later that day we also took the first kick repair out. It took the waves of a held bass under a wide chord for kicks, so the bass was up to 71 cents out of tune at 4% tempo. This table has the new weights, without time and memory. The first three seeds are the ones above, and nobody had used the last three: 3301, 8846 and 5172.

| | With the repair | Without it |
|---|---|---|
| Held pads | 4.5, 5.1, 5.8, 2.1, 0.6, 7.0 | 0.0, 0.0, 0.9, 0.0, 0.0, 1.9 |
| Kicks in a dense mix | 0.7, 3.3, 4.7, 3.6, 4.6, 9.4 | the same |
| **All together** | 10.3, 11.0, 9.5, 8.9, 9.4, 9.9 | **9.8, 10.5, 9.0, 8.6, 9.3, 9.4** |

- **Nothing else changes.** Every other part has the same points on all six seeds. The songs of the exam almost never made the repair act on a kick.
- **What we lose:** on one of the owner's songs, one kick rises too little from 120 to 300 Hz again, at 8%. The test for it is in the repo and marked as a known weakness.
- **Two more tries failed.** The best detector made the kicks whole (4.1 to 1.2 points), but put the notes under drums out of tune (38.5 to 42.3). Notes in tune come first.
- **Pads still break their limit of 5 cents** on two of the six seeds, with 5.9 to 8.1 cents up to 8%.
- **Fast cards, repaired after this table:** at 96 and 192 kHz the machine looked back only 16 ms for a drum. That is less than one wave of a bass below 62 Hz, so some basses were off by the whole tempo. Now it looks back 32 ms on every card, and only notes from 32 to 36 Hz are still off, by 5 to 15 cents. A longer window would repair those too, for about twice the work. At 44.1 and 48 kHz nothing changed, to the last number.
- **Fast cards under a nudge, repaired in step 5:** from 88.2 kHz on, the machine puts its window together out of many small grains. When a nudge made the track slow, a part of the window was still empty, and the machine took its edge for a drum. In 1,000 random scripts with a hard nudge, a tempo that moves and a jump, 218 clicked, up to -7 dB. Now the first grains bring more of the sound before, and below about 0.7 times the speed the window waits for the sound that is missing. None of 1,500 scripts clicks. The start needs 23 grains instead of 19 at 88.2 and 96 kHz, and 47 instead of 39 at 176.4 and 192 kHz. The exam at 96 kHz gives the same numbers as before in every row.
- **Very small loops, a known limit:** laps shorter than 50 ms keep the repetition that they have at 0% tempo, because the window of the machine holds a whole lap. So the laps of 1/16 and 1/32 are up to 15 ms off the beat. For 1/8 we compared 11 speeds from 130 to 190 BPM, 8 tempos and 3 cards with the deck without key lock: up to 150 BPM (50 ms) each lap is within 0.2 ms. Above that, on cards of 44.1 and 48 kHz, 1 to 9 of 100 laps are off by more than 1 ms.

### The other two machines

The two other machines are no longer in the repo. These are the versions that took the exam, each with a layer of our own code around it:

- Bungee [v2.4.43](https://github.com/bungee-audio-stretch/bungee), commit `f52feaf` (MPL-2.0), with [Eigen](https://gitlab.com/libeigen/eigen) 3.4.90, commit `c29c800126982c561e8d0b9255dc65474cd98de3`, and [its PFFFT](https://github.com/bungee-audio-stretch/pffft), commit `02fe7715a5bf8bfd914681c53429600f94e0f536`.
- Signalsmith Stretch [1.4.0](https://github.com/Signalsmith-Audio/signalsmith-stretch), commit `a670068d9aeb64913331d5cc29337b19a457a7df` (MIT), with [Signalsmith Linear](https://github.com/Signalsmith-Audio/linear) 0.6.6, commit `7bb1c8f36794d6980080ce817c91f8da8fe56a66`.

## The lines

| Line | What the ear hears | Source |
|---|---|---|
| click lands, body lands | The beat is off. The click is above 1 kHz, the body below 300 Hz. Both are the moment of half height, so a turned wave doesn't count as late | [SPEC](../SPEC.md#how-we-measure): 1 ms |
| click rises slower, first 5 ms louder | A soft kick without punch. This is the known weakness of the phase vocoder, called transient smearing | [1], [2] |
| heard 1 to 5, 5 to 20, 20 to 40 ms before it | A "whoosh" before the kick (pre-ringing). The ear hides only the last few ms before a loud sound, and at most about 20, so earlier sound counts more | [3] |
| loudest click elsewhere, missing or heard twice | A flam. This is the known weakness of machines that cut and repeat pieces. "Twice" is a click above -12 dB, from about 6 ms away. Closer ones show as a softer first 5 ms | [1] |
| out of tune, added to a pure note | A wrong pitch, or a buzz and false notes around the right one | |
| held sounds: level moves by | Slow wobble, in each critical band by itself. The ear is most sensitive to about 4 movements a second | [4] |
| held sounds: added between notes | Wrong notes and buzz: what lies further than 4 Hz from where a perfect sound has something | |
| held sounds: roughness | Gurgle: a level that goes up and down 15 to 300 times a second, as a fault that comes back with every grain does. -20 dB is a tenth of the level each way. The ear hears it most at about 70 a second. Left out without key lock: there the notes themselves beat at another speed | [4] |
| notes under a kick | A held note that stops, dips, gets another colour or moves to one side while a kick sounds. Each of three notes is followed on each side, 30 ms at a time | |
| bass through kicks | A bass that starts anew at each kick. Its level and its wave are compared before and after the kick | |
| short chords | What is heard before a chord starts and after it stops. The ear forgives more after a sound than before it | [3] |
| distance to perfect | How different the music sounds: the difference in level in each critical band and each 3 ms, on average. Loud parts count more, and what a louder neighbour hides counts little | [5], idea from [6] |
| mono sum louder by | A wide sound gets hollow on one speaker, when the two sides are turned differently | [2] |
| noise and full mix: louder by | Grains with unrelated phases don't add up fully, so noise gets quieter than notes. "Highs" is above 3 kHz, where hats and noise are | |
| worst band louder by | Hats and breath get dull or thin | |
| level at the join, clicks at the join | The loop is heard at each lap | SPEC, rule 31 |
| first kick | What a DJ hears after Cue, with exactly the lead that the machine asks for | |
| slowest grain | The share of a block of 256, with as many grains as fit in a block. The fastest of 9 runs counts for each grain, then the slowest grain | Our limit is 4%, out of the 10% that SPEC gives to everything |

## Reading the table

- The first part gives level and pre-ringing at each tempo, and each held sound by itself. A jump between 0% and 0.1% is a machine that treats normal speed in its own way.
- The held sounds count three times as much as the pure notes, because a machine can have a special way for a pure note. They go from almost pure (a bass with a chord 40 dB below it) to a bass under a kick with side-chain.
- `to 8%` is what DJs use, and counts three times as much as `16%`.
- Two numbers that nobody can tell apart are equal. The limits are in `lines.rs`: `fine` is where the ear starts to hear it, `bad` is where anybody does. **Most of these limits are our own judgment.** They change the overall view, and never the numbers.
- The overall view weighs the groups by importance: kicks 40%, notes and music 25%, left and right 12%, level 10%, normal speed 6%, time and memory 4%, reach and lead 3%. A missed target is listed by name, whatever the total says.

## What to trust

- **Most:** where kicks land, missing kicks, pitch, level, memory. The tests put a known fault in a perfect sound, and the measure gives back its size.
- **Least: the distance to perfect.** One number stands for everything that music can do. It doesn't know that a small fault at the wrong moment can be worse than a larger steady one. Even a network trained on thousands of people's answers agrees with them only in part (correlation 0.87, [6]). Differences below 0.3 dB mean nothing.
- **"What differs from the track" at 0%** is not a fault by itself: a machine may turn notes at normal speed without anybody hearing it. The distance beside it says what is heard.
- **Not measured:** real voices, reverb, live drums, and a kick that is hidden under a loud bass. For those, use `--clips`: it also takes the tracks in `DECK_TRACKS`. When the first two are close, the blind test decides.

## Sources

1. Driedger and Müller, [A Review of Time-Scale Modification of Music Signals](https://www.mdpi.com/2076-3417/6/2/57), 2016.
2. Laroche and Dolson, [Phase-vocoder: about this phasiness business](https://www.ee.columbia.edu/~dpwe/papers/LaroD97-phasiness.pdf), 1997.
3. [Temporal masking](https://ccrma.stanford.edu/~jos/bosse/Temporal_Masking.html), CCRMA, Stanford. Other sources say only 1 to 2 ms.
4. Fastl and Zwicker, Psychoacoustics, chapters [10](https://link.springer.com/chapter/10.1007/978-3-540-68888-4_10) (4 a second) and [11](https://link.springer.com/chapter/10.1007/978-3-540-68888-4_11) (70 a second).
5. Glasberg and Moore, Derivation of auditory filter shapes from notched-noise data, Hearing Research 47, 1990. The spread of masking is a simple version of our own.
6. Roberts and Paliwal, [An Objective Measure of Quality for Time-Scale Modification of Audio](https://arxiv.org/abs/2006.06153), 2020.
