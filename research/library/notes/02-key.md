# The key

**Take our own small finder in chapter 3.** It is [`key`](../key), about 280 lines of Rust without AI. The rules are in [SPEC.md](../SPEC.md) (1 to 5). On 604 pieces that it had never heard, it was right for 67.5%, with a score of 74.1. No program that we ran did better.

**On 24 December we built a second version, and we keep the first.** Version 2 was made to find fewer wrong keys, above all in major. It didn't: 408 of the 604 pieces are right with both. On open music it was a little worse. It stays here as [an experiment](#version-2-an-experiment), and the library doesn't use it.

How sure we are:

- **It is good enough to choose now: sure.** It beats libKeyFinder clearly, and it is at least as good as S-KEY, the neural model by Deezer, and Essentia.
- **It is better than S-KEY and Essentia's best profile: not proven.** The gap is 2 points, and chance alone can make that much on 604 pieces.
- **It is the only one of them that we may ship:** sure for the others, with one open question about ours, which [the owner must decide](#licences).

**One key in three is still wrong.** So the owner must be able to correct a key with one click, and the app should show which ones are "not sure".

## The result

The [GiantSteps key set](https://github.com/GiantSteps/giantsteps-key-dataset): 604 pieces of electronic music, 2 minutes each. The score is the one of rule 5. The range is where the score would lie in 95 of 100 such sets.

| Program | Right | Fifth | Relative | Parallel | Other | Score | Range | Published score |
|---|---|---|---|---|---|---|---|---|
| **Ours** | **67.5%** | 7.3% | 6.6% | 4.6% | 13.9% | **74.1** | 71.0 to 77.2 | |
| S-KEY | 64.4% | 10.4% | 5.8% | 3.6% | 15.7% | 72.1 | 68.9 to 75.3 | [72.1](https://arxiv.org/html/2501.12907v2) |
| Essentia, `edmm` | 64.9% | 9.6% | 3.3% | 6.0% | 16.2% | 71.9 | 68.7 to 75.1 | [70.1](https://arxiv.org/pdf/1706.02921) |
| Essentia, `bgate` | 61.3% | 8.3% | 8.8% | 7.3% | 14.4% | 69.5 | 66.3 to 72.6 | |
| libKeyFinder | 60.4% | 11.1% | 6.5% | 5.6% | 16.4% | 69.0 | 65.9 to 72.3 | [69.2](https://zenodo.org/records/1154586) |
| Essentia, `braw` | 60.1% | 7.6% | 9.6% | 6.3% | 16.4% | 68.0 | 64.8 to 71.4 | |
| Essentia, `edma` | 57.6% | 8.3% | 6.3% | 10.8% | 17.1% | 65.8 | 62.4 to 69.1 | [65.6](https://arxiv.org/pdf/1706.02921) |

- On the same pieces, ours has 2.0 points more than S-KEY (from -0.2 to +4.3), 2.2 more than `edmm` (-0.3 to +4.8), and 5.1 more than libKeyFinder (+2.5 to +7.6).
- **The comparison helps us a little.** Our profiles come from 1,159 other pieces of the same shop. S-KEY and libKeyFinder don't. On another kind of music, the order can change.
- Our numbers for the others are within 0.2 of the published ones, except `edmm` (1.8). So the scoring is right.
- `edmm` never says major. It gets all 93 major pieces wrong.
- **Paid programs that we couldn't run,** published for the same 604 pieces: Mixed In Key 8 has 68.0% right and a score of 74.6, and Traktor 2.11 has 62.5% and 70.4 ([Faraldo 2018](https://zenodo.org/records/1154586), Table 4.12). rekordbox 3.2.2 has 71.9% and 79.6 ([Knees 2015](https://archives.ismir.net/ismir2015/paper/000246.pdf), Table 5). So ours is about as good as Mixed In Key was, and not as good as rekordbox. Newer versions can be better.
- [Keysh, a neural model](01-existing-software.md#4-the-key), reports 71.8% and 76.0. We didn't run it. Its model may not be used in a product that is sold.

**"Sure"** is the chance that the key is right, learned from set 2. `SURE` is 0.5.

| Final set | Pieces | Right | Unrelated key |
|---|---|---|---|
| Sure | 402 | 79.4% | 8.0% |
| Not sure | 202 | 44.1% | 25.7% |
| Chance of 0.7 or more | 232 | 87.9% | 6.0% |

So "sure" is a real help, and no promise. Above 0.9 it says too much: only 20 of 24 were right. Of the 408 right keys, 89 are shown as "not sure".

**For songs that really are in major, "sure" is weak:** of the 45 that it was sure of, 17 are right.

## Open music

On 24 December we also asked the finder about music that nobody had used for it before. The keys come from [FMAKv2](https://zenodo.org/records/12759100) (Stella Wong and Gandalf Hernandez, changed by the authors of STONE, CC BY 4.0). The music comes from the [Free Music Archive](https://github.com/mdeff/fma), 30 seconds of each track. We took only the 530 tracks whose artists allow use in a product that is sold (CC BY, CC BY-SA, CC0 or public domain), out of 5,489.

- **62.3% are right** (330 of 530, by 88 artists). One half was for trying things out: 153 of 268. The other half was a sealed exam and ran once: 177 of 262.
- **In the exam,** 65.3% are right in major and 69.5% in minor. It was sure of 136 tracks, and 74.3% of those are right.
- **This set is far from house and techno.** Only 10 of the 530 tracks have a tag like that. Three artists made a third of them, and 22 are parts of one work by Bach. So it says little about the music of the owner.

## How it works

1. **Tones.** Each 0.4 seconds of the track become a spectrum: how loud each frequency is. We keep the tones that stand out from their neighbours, from 27 to 3,322 Hz. Each moment counts the same.
2. **Tuning.** If all tones lie a little beside the usual notes, we move them back.
3. **Notes.** We add up how much of the 12 notes there is in each of seven octaves. The octaves overlap.
4. **Profiles.** There is one for major and one for minor. They say how much each note speaks for or against a key. We turn them to all 12 notes, and the best of the 24 wins.

**No key** means fewer than 0.25 clear tones in an average moment. Made-up noise, and drums without a pitch, have at most 0.03, and the poorest of 1,159 real tracks has 0.46.

## How we chose

- **Set 2:** the [GiantSteps MTG key set](https://github.com/GiantSteps/giantsteps-mtg-key-dataset), only the 1,159 pieces with one clear key and full confidence. All 1,486 files could be fetched from the mirror in Linz, and all 604 of the final set, with the right checksums. No file name is in both sets, and we found no copy either. For that we compared the sums of step 3: inside each set some pairs are 0.999 to 1 alike, so they are the same piece twice, and the nearest pair between the sets is 0.96.
- `profiles.py` fits the profiles, and judges each piece with profiles made without it. There we had 73.7. Later we also kept each artist on one side, and it stayed 73.7. On the same pieces, S-KEY has 70.0 and the best Essentia profile, `braw`, 70.3.
- **What helped:** listening to 0.4 seconds at once instead of 0.8, and tones that stand out only a little.
- **What didn't:** taking overtones away, keeping only tones that last, counting pairs of notes, and a second kind of loudness. We left them out.
- **The final set ran twice for this finder.** The first result was 74.1. Then a test failed on an ARM processor: for a pure tone, rounding errors counted as more tones. So we now leave out everything that is 100 dB below the loudest tone. The second run gave the same key for all 604 pieces, and one chance changed by 0.001. In set 2, one key of 1,159 changed. No setting was chosen with the final set. Version 2 used it a third time, once.

## Rules 2, 3 and 4

**Rule 3 is broken, on real music and on made-up music.** On real music it is worse: 40 cents change the key of 10 to 15% of the tracks, and 20 cents already of 5%. Rule 2 holds. Rule 4 holds, but only just: before the octaves overlapped, it was 90%.

On real music: the 1,159 pieces of set 2, each one changed and heard again. "Sure" counts those that were sure before.

| Change | Same key, all 1,159 | Same key, the 684 sure ones |
|---|---|---|
| Half the volume, or 3.2 s of silence before it, or 48 kHz, or 96 kHz | 100%, each time | 100% |
| 20 cents higher | 95.1% | 98.8% |
| 20 cents lower | 95.5% | 99.0% |
| 40 cents higher | 90.2% | 93.7% |
| 40 cents lower | 84.7% | 86.7% |
| One semitone higher (the key must be too) | 95.5% | 99.9% |

On made-up music, by [tests written from the rules alone](../key/tests/independent.rs):

- **Rule 2** held in every song.
- **Rule 3:** with one loud low note, as in techno and tuned drums, 59 of 428 songs change their key within 40 cents, mostly between major and minor. A few move by one semitone, one of them with a chance of 0.95 before. The other five kinds of songs: 6 of 1,080, counted again on 24 December. Each of those had a chance of 0.41 or less before. (This note said 0 of 1,072.)
- **Rule 4:** 53 of 1,575 songs miss (3.4%). Tuned drums miss about 13%, techno 6%.

**Why:** many real tracks are a little out of tune by themselves, 5% of them more than 18 cents too low. Another 40 cents bring them near the middle between two notes, or past it, and then the next semitone is really nearer. But that isn't all: when the track stays within 40 cents in total, 2 to 4% still change.

We didn't change the finder after these tests, because we had already seen the final set.

## Where it fails

- **Major.** Of the 93 major pieces in the final set, 39.8% are right, against 72.6% in minor. A quarter get the minor key on the same note. S-KEY (31.2%) and libKeyFinder (36.6%) are no better there.
- **Techno, and drum and bass:** a score of 64 and 65. The best is deep house, with 85.
- **Tuned drums,** also in made-up music: in major only 27 of 180 are right, in minor all 180. The others, major and minor, of 180 each: techno 148 and 180, a melody 129 and 148, a break in another key 179 and 180. House piano, a detuned synth and a pad: all.
- **A drum track can get a key.** A kick that falls to about 50 Hz, with hats and claps, got one in 12 of 12 songs, and we are "sure" of 3 of them (up to 0.68). The rules allow it, because such a kick has a pitch. But the owner would see a key where there is no music.
- **Rule 1 is broken in one odd case.** We add left and right. Notes that are upside down on one side cancel out, and there is no key.
- **Chords that fit two keys.** E minor, C, G and D are G major as much as E minor. One note alone has no major or minor at all: we say its minor key, with a chance of up to 0.70. That counts as "sure", and it shouldn't.
- **Some pieces are hard for everyone.** On 18% of the final set, none of the seven is right. Some of these labels may be wrong. We didn't listen to them.
- Everything real was measured on pieces of 2 minutes. Whole tracks can change their key, and we give only one.

## Time

A track of 6 minutes takes 0.67 s, and one of 2 minutes 0.24 s, on one core of our server, without reading the file. The most memory was 135 MB, with the track itself in it.

## Version 2: an experiment

**The library doesn't use it.** The code is in [`key/examples/candidate`](../key/examples/candidate). It starts from the same 84 numbers, and two things differ:

- **Quiet notes count more.** It takes the logarithm of the 84 numbers in place of the square root. A note that is ten times quieter than another then still counts for something. This matters for the third, the note three or four semitones above the tonic. It alone tells minor and major apart, and it is often quiet.
- **"Sure" also looks at the third.** Two things count: how far the best key is ahead, and how much of the two thirds belongs to it. A key is sure from 0.7 on, in place of 0.5.

Its numbers come from [openly licensed labels](#licences).

### The final set

One run, after the code was finished and the plan was written down. The plan said: take version 2 if its score isn't more than one point lower and its sure keys are right more often. That was the wrong rule. The job was to find more right keys, and it doesn't. So version 1 stays.

| 604 pieces, exact counts | Version 1 | Version 2 | Change, and the range that chance can make |
|---|---|---|---|
| Right | 408 | 408 | 0.0 points (-1.0 to +1.0) |
| Right in major | 37 of 93 | 38 of 93 | +1.1 (-2.4 to +4.9) |
| Right in minor | 371 of 511 | 370 of 511 | -0.2 (-1.0 to +0.6) |
| Score | 74.1 | 74.3 | +0.2 (-0.5 to +0.9) |
| Sure | 402 | 357 | |
| Right when sure | 319 (79.4%) | 295 (82.6%) | |
| Right, but not sure | 89 | 113 | |
| Wrong, but sure | 83 | 62 | |

Only 12 pieces get another kind of answer: 4 became right, and 4 became wrong.

**The stricter limit explains almost the whole gain in "sure".** To see that, we compared both on as many pieces.

| Rounded comparison | Pieces | Version 1 | Version 2 |
|---|---|---|---|
| The final set, the surest of each | 358 | 82.4% right | 82.7% right |
| The final set, the surest of each | 232 | 87.9% | 85.8% |
| Open music, the surest of each | 119 | 78.2% | 75.6% |

*Rounded* means: these numbers come from lists of answers in which the chance has three decimals. A chance just under 0.7 is written as 0.700 there, and then counts as sure. So version 2 has 358 sure pieces in these lists, 296 of them right. The exact count is 357 and 295, as in the table above. On open music the lists have 119 sure tracks, 90 of them right, and the exact count is 117 and 89.

The number itself was more honest in version 2. In the same rounded lists, it promised 85% for its sure keys, and 83% were right. Version 1 promised 73%, and 79% were right. For songs that really are in major, 19 of 40 sure ones were right (version 1: 17 of 45).

### Open music

| Right | Tracks | Version 1 | Version 2 | Change, with whole artists drawn |
|---|---|---|---|---|
| Sealed exam, one run | 262 by 50 artists | 177 (67.6%) | 172 (65.6%) | -1.9 (-5.0 to -0.3) |
| For trying out | 268 by 38 artists | 153 (57.1%) | 156 (58.2%) | +1.1 (0.0 to +2.6) |
| Both | 530 by 88 artists | 330 (62.3%) | 328 (61.9%) | -0.4 (-1.8 to +0.7) |

- **In the exam, version 2 is a little worse,** above all in minor: 92 of 141 are right in place of 98. In major it is 80 of 121 in place of 79. Nine tracks changed between right and wrong, by 5 artists.
- **Sure keys, exact counts:** 89 of 117 right (76.1%), in place of 101 of 136 (74.3%). Right but not sure: 83 in place of 76. As the rounded comparison shows, version 1 is better on as many tracks.

### The pieces that it learned from

1,155 pieces, 375 of them in major. Each one is judged by profiles made without it, without its artist, and without copies of it.

| | Version 1 | Version 2 |
|---|---|---|
| Score | 73.6 | 74.1 (+0.5, from -0.2 to +1.1) |
| Right | 65.9% | 66.2% |
| Right in major | 43.8% | 44.5% |
| Right in minor | 76.5% | 76.7% |
| Right when sure | 78.7%, on 58% of the pieces | 84.2%, on 46% of the pieces |

Version 1 has 82.5% on as many pieces as version 2. So 3.8 of the 5.5 points came from the stricter limit. The other 1.7 didn't come back in the exams.

### Made-up music

Version 2 finds a few more keys, and breaks the rules slightly more often.

| | Version 1 | Version 2 |
|---|---|---|
| The right key | 2,251 of 2,520 | 2,265 of 2,520 |
| Rule 3 broken, one loud low note | 59 of 428 | 62 of 428 |
| Rule 3 broken, the other songs | 6 of 1,080 | 11 of 1,080 |
| Rule 4 broken | 53 of 1,575 | 59 of 1,575 |

Nobody measured rules 2 to 4 on real music with version 2, because we didn't fetch the sound again.

### What else we tried

About 160 ways to decide, all from the same 84 numbers and all judged on set 2.

| Way | Score against the logarithm | |
|---|---|---|
| The best of 121 ways, chosen without the pieces that judge it | 0.0 (-1.1 to +1.0) | No gain. Three points more right in major, one fewer in minor |
| Small neural networks, up to 128 units | up to +0.9, chance can make that | 5,738 numbers in place of 170, for a gain that we can't prove |
| Several kinds of major and minor (with the square root) | | 0.1 to 1.3 points worse than version 1 |
| Major made more likely | | Only a trade: 9 points more in major, 6 fewer in minor, and a lower score |
| Learning also from open music | 0.0 | No help |
| Learning only from open music | -6.8 | Too different from dance music |

**The limit is in the 84 numbers.** Of 377 pieces in major, 151 were never right in 30 different answers. In minor pieces, the major third is as strong as the minor third (7.7% and 7.3% of all notes). One reason can be the overtones of the tonic: the fifth one is a major third. We didn't test that. So the next step for major is a better ear, from the sound to the 84 numbers, and that needs music that we may use.

## Licences

| Program | Version | Licence | In an MIT app? |
|---|---|---|---|
| Ours | `VERSION` 1, with `realfft` 3.5.1 | MIT. The keys that it learned from name no licence | Open, see below |
| libKeyFinder | 2.2.8, with `keyfinder-cli` 788e010 | GPL 3 | No |
| Essentia | 2.1b6.dev1389 | AGPL 3 | No |
| S-KEY | 80d9590 | Code MIT. [Weights](https://github.com/deezer/skey#-license): only for non-commercial research | No |

**A question for the owner: may the finder keep its numbers?** The two GiantSteps sets name no licence. Version 1 has 170 numbers calculated from the first one, and no music or labels. We see no problem in that, but nobody has told us that we may, and this is no legal advice. Nothing is decided yet. There are three ways:

1. **Keep them,** and ask the authors of the list before anything is sold.
2. **Learn version 1 again from labels with a licence.** The author of the list published the same 1,486 pieces as the [Beatport EDM Key Dataset](https://zenodo.org/records/1101082), under CC BY-SA 4.0. That licence allows a product that is sold, when we name the author. Nobody has built this. On 1,131 pieces of set 2, version 1's way had a score of 73.4 with these labels, so it looks about as good. It would need its own check.
3. **Take version 2.** It learned from those labels already. But it finds no more right keys, and was a little worse on open music.

**Our advice:** the first way for now, because nothing is sold. The second way before something is.

**What the licence of ways 2 and 3 asks:** "SA" means that a changed version of the data must have the same licence. If somebody calls our numbers a changed version, that table must be under CC BY-SA 4.0 too. The rest of the app stays MIT. Of the 1,159 pieces that version 1 learned from, 1,125 have the same key in that data set, 6 have another one, 24 have several keys, and 4 are left out. The sources of both versions are in [SOURCES.md](../key/SOURCES.md).

The sound belongs to the shop and its artists. We ship none of it, and only counted notes in it.

## Do it again

Everything over many tracks ran on GitHub's machines. The music stays out of git. The script `audio_dl.sh` in each set downloads its files.

```sh
cd research/library
# A list for set 2 and one for the final set
awk -F'\t' '$3+0==2 && $2 ~ /^[A-G]#? (major|minor) *$/ {print $1".LOFI\t"$2}' MTG/annotations/annotations.txt > mtg.tsv
for f in GS/annotations/key/*.key; do printf '%s\t%s\n' "$(basename $f .key)" "$(tr -d '\r\n' < $f)"; done > gs.tsv
# The profiles, rules 2 to 4, and the result
cargo run --release -p library-key --example sums -- MTG/audio mtg.tsv 4 > sums.tsv && python key/profiles.py sums.tsv
cargo run --release -p library-key --example exam -- MTG/audio mtg.tsv --threads 4 --rules
cargo run --release -p library-key --example exam -- GS/audio gs.tsv --threads 4 --answers ours.txt
# Without music, from the numbers alone: version 1, then version 2
cargo run --release -p library-key --example exam -- --sums sums.tsv
cargo run --release -p library-key --example exam -- --sums sums.tsv --candidate
# The numbers of version 2. First put the keys of the licensed labels (Beatport-EDM-Key-Dataset.xlsx, column main_key,
# the first key of several) in place of those in sums.tsv. artists.tsv has the name of each track, a tab, and its artists.
python key/examples/candidate/profiles.py artists.tsv sums.tsv
# The others, outside the repo, each with its own standard settings
keyfinder-cli FILE.mp3
python -c "import sys, essentia.standard as e; print(e.KeyExtractor(profileType='edmm')(e.MonoLoader(filename=sys.argv[1])()))" FILE.mp3
skey FILE.mp3 --device cpu
```
