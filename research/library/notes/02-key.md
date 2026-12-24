# The key

**Take our own small finder in chapter 3.** It is [`key`](../key), about 260 lines of Rust without AI. The rules are in [SPEC.md](../SPEC.md) (1 to 5). On 604 pieces that it had never heard, it was right for 67.5%, with a score of 74.1. No program that we ran did better.

How sure we are:

- **It is good enough to choose now: sure.** It beats libKeyFinder clearly, and it is at least as good as S-KEY, the neural model by Deezer, and Essentia.
- **It is better than S-KEY and Essentia's best profile: not proven.** The gap is 2 points, and chance alone can make that much on 604 pieces.
- **It is the only one of them that we may ship:** sure for the others, with one open question about ours, see [Licences](#licences).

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

So "sure" is a real help, and no promise. Above 0.9 it says too much: only 20 of 24 were right.

## How it works

1. **Tones.** Each 0.4 seconds of the track become a spectrum: how loud each frequency is. We keep the tones that stand out from their neighbours, from 27 to 3,322 Hz. Each moment counts the same.
2. **Tuning.** If all tones lie a little beside the usual notes, we move them back.
3. **Notes.** We add up how much of the 12 notes there is in each of seven octaves. The octaves overlap. That gives 84 numbers.
4. **Quiet notes.** We take the logarithm of these numbers. A note that is ten times quieter than another then still counts for something. This matters for the third, the note that makes a key major or minor: it is often quiet.
5. **Profiles.** There is one for major and one for minor. They say how much each note speaks for or against a key. We turn them to all 12 notes, and the best of the 24 wins.
6. **How sure.** Two things count: how far the best key is ahead, and how much of the two thirds belongs to it. When the minor third and the major third are both there, we are less sure.

**No key** means fewer than 0.25 clear tones in an average moment. Made-up noise, and drums without a pitch, have at most 0.03, and the poorest of 1,159 real tracks has 0.46.

## How we chose

- **Set 2:** the [GiantSteps MTG key set](https://github.com/GiantSteps/giantsteps-mtg-key-dataset), only the 1,159 pieces with one clear key and full confidence. All 1,486 files could be fetched from the mirror in Linz, and all 604 of the final set, with the right checksums. No file name is in both sets, and we found no copy either. For that we compared the sums of step 3: inside each set some pairs are 0.999 to 1 alike, so they are the same piece twice, and the nearest pair between the sets is 0.96.
- `profiles.py` fits the profiles, and judges each piece with profiles made without it. There we had 73.7. On the same pieces, S-KEY has 70.0 and the best Essentia profile, `braw`, 70.3.
- **What helped:** listening to 0.4 seconds at once instead of 0.8, and tones that stand out only a little.
- **What didn't:** taking overtones away, keeping only tones that last, counting pairs of notes, and a second kind of loudness. We left them out.
- **The final set ran twice.** The first result was 74.1. Then a test failed on an ARM processor: for a pure tone, rounding errors counted as more tones. So we now leave out everything that is 100 dB below the loudest tone. The second run gave the same key for all 604 pieces, and one chance changed by 0.001. In set 2, one key of 1,159 changed. No setting was chosen with the final set.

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
- **Rule 3:** with one loud low note, as in techno and tuned drums, 59 of 428 songs change their key within 40 cents, mostly between major and minor. A few move by one semitone, one of them with a chance of 0.95 before. The other five kinds of songs: 0 of 1,072.
- **Rule 4:** 53 of 1,575 songs miss (3.4%). Tuned drums miss about 13%, techno 6%.

**Why:** many real tracks are a little out of tune by themselves, 5% of them more than 18 cents too low. Another 40 cents bring them near the middle between two notes, or past it, and then the next semitone is really nearer. But that isn't all: when the track stays within 40 cents in total, 2 to 4% still change.

We didn't change the finder after these tests, because we had already seen the final set.

## Where it fails

- **Major.** Of the 93 major pieces in the final set, 39.8% are right, against 72.6% in minor. A quarter get the minor key on the same note. S-KEY (31.2%) and libKeyFinder (36.6%) are no better there.
- **Techno, and drum and bass:** a score of 64 and 65. The best is deep house, with 85.
- **Tuned drums,** also in made-up music: in major only 27 of 180 are right, in minor all 180. The others, major and minor, of 180 each: techno 148 and 180, a melody 129 and 148, a break in another key 179 and 180. House piano, a detuned synth and a pad: all.
- **A drum track can get a key.** A kick that falls to about 50 Hz, with hats and claps, got one in 12 of 12 songs, with a chance of up to 0.68. The rules allow it, because such a kick has a pitch. But the owner would see a key where there is no music.
- **Rule 1 is broken in one odd case.** We add left and right. Notes that are upside down on one side cancel out, and there is no key.
- **Chords that fit two keys.** E minor, C, G and D are G major as much as E minor. One note alone has no major or minor at all: we say its minor key, with a chance of up to 0.70.
- **Some pieces are hard for everyone.** On 18% of the final set, none of the seven is right. Some of these labels may be wrong. We didn't listen to them.
- Everything real was measured on pieces of 2 minutes. Whole tracks can change their key, and we give only one.

## Time

A track of 6 minutes takes 0.67 s, and one of 2 minutes 0.24 s, on one core of our server, without reading the file. The most memory was 135 MB, with the track itself in it.

## Licences

| Program | Version | Licence | In an MIT app? |
|---|---|---|---|
| Ours | `VERSION` 2, with `realfft` 3.5.1 | MIT. The keys that we learned from: CC BY-SA 4.0 | Yes, with the name of the source |
| libKeyFinder | 2.2.8, with `keyfinder-cli` 788e010 | GPL 3 | No |
| Essentia | 2.1b6.dev1389 | AGPL 3 | No |
| S-KEY | 80d9590 | Code MIT. [Weights](https://github.com/deezer/skey#-license): only for non-commercial research | No |

**Our profiles now come from labels with a known licence.** Version 1 learned from the GiantSteps MTG key set on GitHub, which names no licence. Its author published the same 1,486 pieces as the [Beatport EDM Key Dataset](https://zenodo.org/records/1101082), under CC BY-SA 4.0. That licence allows a product that is sold, when we name the author. We learned again from those labels. Of the 1,159 pieces that version 1 used, 1,125 have the same key there, 6 have another one, and 28 have several keys or none, so we left them out. This cost 0.2 points on the development set, which chance alone can make.

**What stays open:** "SA" means that a changed version of the data must have the same licence. We ship 173 numbers calculated from it, and no music or labels. If somebody calls those numbers a changed version, the table must be under CC BY-SA 4.0 too. The rest of the app stays MIT. The sound belongs to the shop and its artists. We don't ship it, and only counted notes in it. This is no legal advice.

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
# The others, outside the repo, each with its own standard settings
keyfinder-cli FILE.mp3
python -c "import sys, essentia.standard as e; print(e.KeyExtractor(profileType='edmm')(e.MonoLoader(filename=sys.argv[1])()))" FILE.mp3
skey FILE.mp3 --device cpu
```
