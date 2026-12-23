# How others find the tempo, the beats and the first beat

Sources: Mixxx [`1a41440`](https://github.com/mixxxdj/mixxx/tree/1a4144019433aff4faf1cf75f41de92ce0b79ee7) (GPL-2.0-or-later) with the Queen Mary library inside it, OpenDeck [`38a68a0`](https://github.com/audiodestrukt/freedj-3000/tree/38a68a09ee287a26723c95d5d0adee05d4261b75) (GPL-2.0-or-later), cyanbox [`5f54f5a`](https://github.com/cyanreg/cyanbox/tree/5f54f5ab4c417997397796e9869269a074eb5554) (BSD-2-Clause), their public reports, and the papers linked below. Ideas only, in plain words.

One model read everything and wrote this note (Opus 5.6). It ran none of the programs. "By reading" is a conclusion from the source. "Measured" is a number that the authors published, on their own test music. Nobody measured these ideas on our tracks. For cyanbox we read most of its long description and only a small part of its code. This note prepares the next repairs of the [beat finder](06-beat-finder.md), whose results are not repeated here. **The proposals are those of the reader.**

## Summary

- **Half a beat off is the common error of everybody.** Mixxx has an open report about it. OpenDeck had it on 50 of 226 tracks. In a study on drum and bass, it was the only beat error.
- **Louder is not the answer.** No single range of sound picks the right side on every track. What helps is a second witness that doesn't depend on loudness.
- **The best such witness is the build of the track.** New parts begin on a beat, not between two beats. cyanbox quotes 153 right of 155 for it.
- **One number for "sure" hides the question.** cyanbox has a separate warning for each kind of error. Mixxx keeps none, and OpenDeck always writes 0.8.
- **The numbers of Beat This! are not a measure of doubt.** Its authors trained it to sound sure.
- **The first beat of the bar gets better by adding up many weak votes.** In drum and bass, 75% right per beat became 95% right per track.

## A. The kick, or a plucked bass between the kicks

What the programs do:

| | Which sounds count | Check for half a beat |
|---|---|---|
| Mixxx | [One curve](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/analyzer/plugins/analyzerqueenmarybeats.cpp#L25-L36) for the whole sound. Kick, bass and hats are not told apart (by reading) | None (by reading). The user can move the grid by half a beat |
| OpenDeck | [Three ranges](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/analysis/src/beat.rs#L199-L240), each divided by its own average. The middle, with the click of the kick, counts most, and the hats least | Only through these weights (by reading) |
| cyanbox | [Four ranges](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L168) | [Two witnesses](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L722): kicks on the beats against kicks between them, and the build of the track. Where the music starts after silence is a third |

- **Mixxx:** a report from January 2026 says that [half of the grids are half a beat off](https://github.com/mixxxdj/mixxx/issues/15848). A developer confirms the fault: it comes when the snare or the hats weigh more than the kick.
- **OpenDeck:** the highs had about 60 times more numbers in the sum than the bass. After each range got its own average, [50 wrong tracks became 27](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/CHANGELOG.md?plain=1#L1506). With tempo and place searched together over the whole piece, 27 became 12. Measured against rekordbox, which is only another program.
- **cyanbox:** the build of the track is right on 153 of 155 grids, the kicks alone on 150. The number comes from another project, rbxport, that we didn't open.

Which evidence is cheap, and what can fool it:

| Evidence | Good for | Fooled by | Verdict |
|---|---|---|---|
| **New parts begin on a beat** | Any track with changes. Doesn't depend on the sound of the kick | Short pieces, tracks that never change, one long fill before a part | **Take it** |
| **Low sound only at the start of the beat.** A kick fills the first 80 ms, a held bass fills the whole beat. cyanbox uses this to see [where the drums come in](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L1168), right on 38 of 39 tracks. | Held and rolling bass | A short plucked bass, and a long 808 kick. So it is weak for exactly our case | Adapt it, as one witness |
| **Click at the attack**, from about 1 to 5 kHz | Most house and techno kicks | Soft kicks, hats and claps between the kicks, a bass with a click of its own | Adapt it. Judge the click only where the low sound rises too |
| **The bass changes its note, the kick doesn't** | Basslines with more than one note | A bass on one note. A kick tuned to the song | Adapt it. No program here uses it for this. It is our own idea |
| **The pitch falls after the attack** | 808-like kicks. In the [circuit of the TR-808](https://www.dafx14.fau.de/papers/dafx14_kurt_james_werner_a_physically_informed,_ci.pdf), the pitch jumps up by more than an octave, but only for about 6 ms. A slow fall follows | 6 ms is less than half a turn of a 50 Hz wave, too short for a usual Fourier window. Many plucked basses fall too | Leave it for now. It costs the most work for the least safe answer |
| **Snare or clap on every second beat** | House, techno, drum and bass. It fits only one side of the grid | Tracks without a snare. A snare in the same place as the plucked bass | **Take it**, as a witness |
| **Hats between the kicks** | Much house has its open hat there | Hats on every eighth, or on the beat | Only a weak hint |
| **Who plays alone** in intros and breaks | A kick alone at the start or the end, as DJs like it | A bass or hats alone in a break. cyanbox saw [74 beats at the end](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L256) with everything half a beat away from the kicks | Adapt it. Only a part with a clear click and low sound may vote |

Splitting the sound into notes and hits with [median filters](https://dafx10.iem.at/proceedings/papers/DerryFitzGerald_DAFx10_P15.pdf) is simple and fast. But a plucked bass begins with a hit too, so it doesn't solve this error by itself. **Leave it.**

**Proposal.** Keep the choice of the tempo as it is. Then ask one separate question about the winner: on the beat, or half a beat later? Let several witnesses answer it. Loudness is only one of them. Count in how many parts of the track each witness wins, so that one loud part can't decide alone.

## B. Honest doubt

| | How sure it says it is |
|---|---|
| Mixxx | Nothing is kept (by reading) |
| OpenDeck | [Always 0.8](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/analysis/src/beat.rs#L119-L123) |
| cyanbox | One number for how many windows of 16 beats rise at the grid, and [a named warning](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L757) for each question: half or double, half a beat, weak first beat, cut, other tempo, no kicks |
| Beat This! | A number for every moment, but trained to be too sure |

- **Agreement of different finders works.** [Zapata and others](https://archives.ismir.net/ismir2012/paper/000157.pdf) let five beat trackers vote on 1360 pieces that people had marked. Where the five agreed, the score was about 90%, and 59% where they didn't. About 73% of the pieces were in the first group.
- **But their score also accepts beats that are half a beat off.** Finders that read the same loudness make the same half-beat error, and then agree on it. So agreement only counts between witnesses of a different kind.
- **The distance to the second-best answer** is what we use now. It says nothing when both answers read the same loud bass. A loud wrong grid wins clearly.
- **Agreement between parts** catches cuts and a changed tempo. It doesn't catch a bass that plays through the whole track.
- **Beat This! was trained on until it sounds sure**, also where it can't know. [The authors say so](https://arxiv.org/abs/2407.21658): it was good for their score. Neural networks are [often too sure](https://arxiv.org/abs/1706.04599) anyway. The usual repair is one number, set on music that was used for nothing else.

**Take** the separate questions. **Adapt** the agreement: only between different kinds of evidence. **Leave** any fixed number.

**Proposal.** Four doubts instead of one: tempo, half a beat, cut, first beat. The window can still show a single "not sure", with the reason next to it. Set each limit on one group of tracks, and count on another. Always report two numbers together: how many "sure" answers are wrong, and how many right answers are "sure". One alone can always be made to look good.

## C. A cut, or another tempo

- **Mixxx** can be tricked by breaks without beats and by sudden changes of tempo. [Its own source says so](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/lib/qm-dsp/dsp/tempotracking/TempoTrackV2.cpp#L411-L414). Afterwards it [cuts the beats into even stretches](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/track/beatutils.cpp#L51), and [builds one grid](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/track/beatutils.cpp#L140) from the longest one. Stretches at the start and the end are used to make it longer if they fit. If they don't fit, nobody is told (by reading).
- **OpenDeck** reads [only the first two minutes](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/analysis/src/beat.rs#L19). It can't see a later cut. **Leave it.**
- **cyanbox** works in [two steps](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L256). A search proposes many possible cuts, up to twenty on a steady techno track. Then each must prove itself. One line that fits both sides removes the cut. So does a break with the same line before and after it. Each side must fit its own line clearly better than the line of the other side.
- **An exact half beat needs more proof.** cyanbox wants 64 beats for a new place at the same tempo, and 128 if the new place is half a beat away. A bass and hats without a kick look exactly like such a cut.
- **Near the start and the end** a new tempo needs about 21 seconds there, and a new place 64 beats. Shorter parts keep the old grid. On made-up tracks, a jump from 124 to 130, a cut of 0.2 s and a change from house to drum and bass were all found, within 1.3 ms.

**Take** the two steps, and the longer proof for half a beat. Our own check looks at parts of at least 32 beats. A cut in the middle of the last part can hide there, because half of its drums still fit (by reasoning, not measured).

**Proposal.** Add a check that only raises a doubt. Measure how far the drums are from the grid along the track. Look for one place where this distance jumps and then stays. Start one search at each end, so that a short last part isn't averaged away. A second grid after the cut can come later, because the beats file must allow it first.

## D. Drum and bass, breakbeats, syncopation

- **A straight grid with a narrow range of tempos goes very far.** [Vande Veire and De Bie](https://asmp-eurasipjournals.springeropen.com/articles/10.1186/s13636-018-0134-8) search from 160 to 190 only, with one tempo for the whole track. They judged 159 of 160 tracks right by ear, and 98.2% of 220 others. The four wrong ones had the right tempo and were **exactly half a beat off**.
- **They count rises in 40 ranges of sound**, spaced as we hear them, and not only the low ones. So the snare counts too (by reading).
- **The kicks alone point to the wrong place.** The usual pattern has a kick on beat 1 and one between beats 3 and 4. cyanbox first read a 175 track as 87.5, with a confidence of 1.00. Only its separate warning for half or double was right. Now [kick and snare together](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L603) choose the beats.
- **Three beats read as two, or five as four**, stay hard for all. OpenDeck has [four such tracks and drum and bass](https://github.com/audiodestrukt/freedj-3000/issues/91) on its list. Mixxx reads [126 as 84](https://github.com/mixxxdj/mixxx/issues/11555).
- **Narrowing the tempos by style** also helps in [a study](https://www.cp.jku.at/research/papers/Hoerschlaeger_etal_SMC_2015.pdf) on the GiantSteps set. But it needs to know the style, and a wrong style gives a wrong tempo. **Leave it**, unless the owner gives the style.

**Proposal.** When the kicks don't come on every beat, stop asking "where are the loudest low sounds?". Ask which grid has a snare on beats 2 and 4 **and** a kick on beat 1. Look at the average bar over the whole track, in steps of half a beat.

## E. The first beat of the bar

| | How it chooses | How it adds up | Doubt |
|---|---|---|---|
| Mixxx | It doesn't. A [comment](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/track/beatutils.cpp#L312-L322) would like to. A part of the library that could do it [is there](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/lib/qm-dsp/dsp/tempotracking/DownBeat.cpp), and we found nothing that uses it | | None |
| OpenDeck | The first beat [with enough bass](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/analysis/src/beat.rs#L379-L387) | One moment decides | None |
| cyanbox | [New parts, new bass notes, start of the music](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L722), and Beat This! if it is there | Votes for each beat of the bar | A warning if the best has less than 1.2 times the second |
| Vande Veire and De Bie | A small trained model: loudness, colour and rises of a beat, compared with its neighbours | Adds up over the track, without intro and outro | Not given |
| Beat This! | A large trained model | Each moment alone, no rule about bars | Too sure |
| [Böck and others](https://archives.ismir.net/ismir2016/paper/000186.pdf) | A trained model | The most likely path through all bars. No change of bar length | Not given |

- **Adding up is strong.** In the drum and bass study, the small model was right for 75.4% of the beats, and for 95.3% of 43 new tracks. On 214 others it reached 98.1%. A general model for all music reached 87.5% on 160 tracks. These are not the same tracks, so the difference is only a hint.
- **Drum and bass has its own error.** [Hockman and others](https://archives.ismir.net/ismir2012/paper/000169.pdf) got 74.7% on 206 pieces of jungle and hardcore. Four other methods got from 7.4% to 51.3%. Beats 1 and 3 are easy to swap, because both halves of the bar look alike. When 2 or 4 wins, the method usually took the snare for the first beat.
- **Only peaks may vote.** If every small change counts, all beats get nearly the same sum: the best had 3% more than the second. With only the highest points, it had 2.8 times as much (cyanbox, quoting rbxport).
- **Where the bass comes in** is a fair witness and a bad judge. OpenDeck [tried several rules](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/docs/bugfixes/beat-one-from-the-bass.md) on 31 house tracks. "The first beat of the file" had 25 right, "new parts" 23, and "the bass comes in" 27. It repaired 4 tracks with a short lead-in, and broke 2 others.
- **A pickup** needs no special rule if the whole track votes: the beats before the first strong one are then simply the end of a bar. This is how we do it already.
- **An odd number of bars** does no harm to the beat of the bar. It only matters for groups of 8 or 16 bars, which we don't draw.
- **An extra or missing beat in the middle** moves all bars after it. cyanbox lets the bar move only if the new place holds for [at least 64 beats](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L1017) and wins there by 4 to 1. When Beat This! was wrong between 1 and 3, it won by 2.4 to 3.3. Real moves won by 4.3 or more. Allowing short bars anywhere made the results worse.

**Take** the votes over the whole track. **Adapt** new parts and bass notes as extra voters. **Leave** a free path with short bars anywhere.

**Proposal.** The model stays the main voter. New parts and changes of the bass note vote separately, without AI. If they clearly choose another beat than the model, the answer is "not sure". Treat 1 against 3 as its own doubt in drum and bass.

## F. The exact start of the kick

- **The low sound is late.** One turn at 50 Hz takes 20 ms. In cyanbox, the body of the kick came [5 to 15 ms after the click](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L223) on one track. It also happens that a bass begins before the kick.
- **So the click gives the time**, and the low sound only when the higher ranges show nothing. On made-up tracks this was within 1.8 ms.
- **The earliest rise of all ranges** was tried there and dropped: a rolling bass starts before the kick.
- **rekordbox puts its line early.** OpenDeck found it about 6 ms before the attack, and copies that. We put it on the start itself. **Leave it.** It only matters if we compare our grids with those of rekordbox.
- **Beat This! can't help here.** It has 50 steps a second. On one track its beats came 49 ms late (cyanbox).

**Proposal.** Our rule of 6 beats in 10 stays. If the same beats also have a clear click above 1 kHz, and this click comes before the low rise, use it. Do this only within a few milliseconds of the present answer, so it can never move the grid to another sound.

## G. Time and memory

| | Time | Notes |
|---|---|---|
| cyanbox without AI | [0.29 s](https://github.com/cyanreg/cyanbox/blob/5f54f5ab4c417997397796e9869269a074eb5554/docs/BEATS.md?plain=1#L1394) for 4.5 minutes, one thread | Most of it is the Fourier transform. About 1.35 MB per minute on top of the sound |
| Drum and bass study | 12 s per track for all its work, on a laptop | From 2018. A general model took 35 s only for the bars, their own 4.5 s |
| Beat This! | Ours is in [note 06](06-beat-finder.md) | About 20 million numbers in the full model |

- **A model can listen to only a few places.** [Maezawa](https://archives.ismir.net/ismir2017/paper/000009.pdf) lets a simple tracker find the pulse, and asks a slow network only where the answer helps most. It used the network 98% less, without losing accuracy, and halved the errors of place.
- **The new witnesses need one Fourier transform of the track**, in few ranges. By the numbers of cyanbox, that is well under a second on a desktop computer. Nobody measured it on a Raspberry Pi.

## H. Proposals, in order

"Gain" is what the proposal aimed at, before anything was measured. The counts of faults are those of the finder at that time. We then built 1, 2 and 5 as witnesses, and other forms of 3 and 4. Instead of 6, the first beat got a stricter rule for "sure". [Note 06](06-beat-finder.md) says how the finder works now, and what that changed.

| | Proposal | Expected gain | What it can break | How to test it |
|---|---|---|---|---|
| 1 | **A separate question for half a beat (A).** Witnesses: click together with a low rise, snare on every second beat, low sound only at the start, changing notes. First only a doubt, later a move | Most of the 60 tracks with a plucked bass that are wrong and "sure" | Soft kicks, 808 kicks and hats between the kicks can become "not sure". Moving a right grid is worse, so begin with the doubt | The same 140 tracks with and without the bass, then new ones. Count each witness alone first, on both sides of the grid. Drop a witness that is right in less than 9 of 10 |
| 2 | **New parts as a witness (A, E).** Only the highest points vote, for 1, 2, 4 and 8 bars | The half-beat error where the bass looks like a kick in every way. Also the first beat without the model | Pieces of 30 seconds have too few changes. Then it must stay silent | Our made-up tracks change on bars by design, so they are too kind to it. Test also with changes one beat early, without changes, and on real pieces with marked beats |
| 3 | **Four doubts, each with its own limit (B)** | Shows which repair works. Can turn more of the right real pieces into "sure" | More limits fit the tuning tracks too well | Set on one half, count on the other. Report wrong among "sure" and "sure" among right, together |
| 4 | **A search for one lasting jump, from both ends (C)** | The 5 of 140 cut tracks that are still wrong and "sure" | Intros with only bass and hats look like a cut of half a beat. Ask for 128 beats there | Cuts at random places, also in the first and last 40 seconds, of 1/8 to 7/8 of a beat. And tracks with a break but without a cut |
| 5 | **Kick and snare together for broken beats (D)** | Drum and bass that is half a beat off without the model | House with a clap on every beat | Made-up patterns with kicks on 1 and between 3 and 4, with and without extra snares. Real drum and bass with marked beats |
| 6 | **Extra voters for the first beat (E)**, and a doubt for 1 against 3 | The wrong first beats in drum and bass, and part of the 8 wrong and "sure" real pieces | More right answers become "not sure" | The same half of the real pieces for the limit, the other half for the count. Report drum and bass apart |
| 7 | **The click for slow kicks (F)** | The grids that are up to 7 ms late | A hat that comes a little before the kick | Slow kicks under a loud bass, with hats from 10 ms before to 10 ms after |
| 8 | **The model only where the witnesses disagree (G)** | Less waiting, and perhaps a way to use the model on the deck | Loses the check on tracks where all witnesses are wrong together | Compare with the full model on the same tracks. Do this last |

**For every test: measure the place of the beats, and not only the tempo.** Mixxx has a [public test on 142 free tracks](https://github.com/mixxxdj/mixxx/pull/15763). A reader showed there that its count of "accurate" grids only looks at the tempo. A grid exactly half a beat off counts as right. Our own set with only tempos has the same limit.

## What we didn't check

- We found no published test of kick against plucked bass. The table in A is our judgement, except where a link stands.
- We read only the short summaries of the studies on median filters and on [repairing tempo errors](https://archives.ismir.net/ismir2017/paper/000137.pdf). We used nothing from the second one.
- We couldn't open the older study on [downbeats by change of sound](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/lib/qm-dsp/dsp/tempotracking/DownBeat.cpp) that the unused part of Mixxx follows, nor the project rbxport.
- The measured numbers of OpenDeck and cyanbox come from the music of their authors. The same tracks were used to choose some of their rules.
