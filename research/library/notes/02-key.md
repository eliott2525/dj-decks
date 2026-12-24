# The key

**Take our own small finder in chapter 3.** It is [`key`](../key), about 300 lines of Rust without AI. The rules are in [SPEC.md](../SPEC.md) (1 to 5). On 604 pieces that it had never heard, it was right for 67.5%, with a score of 74.3. No program that we ran did better.

**Version 2, of 24 December, doesn't find more right keys.** It was made to make fewer mistakes, above all in major. That didn't work: 408 of the 604 pieces are right, exactly as many as before. On [open music](#a-third-set-open-music) it is about as good as version 1 too, and a little worse on one half. We advise version 2 for another reason: its numbers come from [labels that a product may use](#licences), and those of version 1 don't. When it says "sure", it is right for 82.6% in place of 79.4%, but only because we made the limit stricter.

How sure we are:

- **It is good enough to choose now: sure.** It beats libKeyFinder clearly, and it is at least as good as S-KEY, the neural model by Deezer, and Essentia.
- **It is better than S-KEY and Essentia's best profile: not proven.** The gap is 2 points, and chance alone can make that much on 604 pieces.
- **It is the only one of them that we may ship:** sure for the others, with one open question about ours, see [Licences](#licences).

**One key in three is still wrong.** So the owner must be able to correct a key with one click, and the app should show which ones are "not sure".

## The result

The [GiantSteps key set](https://github.com/GiantSteps/giantsteps-key-dataset): 604 pieces of electronic music, 2 minutes each. The score is the one of rule 5. The range is where the score would lie in 95 of 100 such sets.

| Program | Right | Fifth | Relative | Parallel | Other | Score | Range | Published score |
|---|---|---|---|---|---|---|---|---|
| **Ours, version 2** | **67.5%** | 7.9% | 6.3% | 4.6% | 13.6% | **74.3** | 71.2 to 77.3 | |
| Ours, version 1 | 67.5% | 7.3% | 6.6% | 4.6% | 13.9% | 74.1 | 71.0 to 77.2 | |
| S-KEY | 64.4% | 10.4% | 5.8% | 3.6% | 15.7% | 72.1 | 68.9 to 75.3 | [72.1](https://arxiv.org/html/2501.12907v2) |
| Essentia, `edmm` | 64.9% | 9.6% | 3.3% | 6.0% | 16.2% | 71.9 | 68.7 to 75.1 | [70.1](https://arxiv.org/pdf/1706.02921) |
| Essentia, `bgate` | 61.3% | 8.3% | 8.8% | 7.3% | 14.4% | 69.5 | 66.3 to 72.6 | |
| libKeyFinder | 60.4% | 11.1% | 6.5% | 5.6% | 16.4% | 69.0 | 65.9 to 72.3 | [69.2](https://zenodo.org/records/1154586) |
| Essentia, `braw` | 60.1% | 7.6% | 9.6% | 6.3% | 16.4% | 68.0 | 64.8 to 71.4 | |
| Essentia, `edma` | 57.6% | 8.3% | 6.3% | 10.8% | 17.1% | 65.8 | 62.4 to 69.1 | [65.6](https://arxiv.org/pdf/1706.02921) |

- On the same pieces, version 1 has 2.0 points more than S-KEY (from -0.2 to +4.3), 2.2 more than `edmm` (-0.3 to +4.8), and 5.1 more than libKeyFinder (+2.5 to +7.6).
- **The comparison helps us a little.** Our profiles come from other pieces of the same shop. S-KEY and libKeyFinder don't. On another kind of music, the order can change.
- Our numbers for the others are within 0.2 of the published ones, except `edmm` (1.8). So the scoring is right.
- `edmm` never says major. It gets all 93 major pieces wrong.
- **Paid programs that we couldn't run,** published for the same 604 pieces: Mixed In Key 8 has 68.0% right and a score of 74.6, and Traktor 2.11 has 62.5% and 70.4 ([Faraldo 2018](https://zenodo.org/records/1154586), Table 4.12). rekordbox 3.2.2 has 71.9% and 79.6 ([Knees 2015](https://archives.ismir.net/ismir2015/paper/000246.pdf), Table 5). So ours is about as good as Mixed In Key was, and not as good as rekordbox. Newer versions can be better.
- [Keysh, a neural model](01-existing-software.md#4-the-key), reports 71.8% and 76.0. We didn't run it. Its model may not be used in a product that is sold.

**Version 1 and 2 on the same 604 pieces:** the score changes by +0.2 (from -0.5 to +0.9). In major, 40.9% are right in place of 39.8% (+1.1, from -2.4 to +4.9). In minor, 72.4% in place of 72.6%. Only 12 pieces get another kind of answer: 4 became right, and 4 became wrong.

### What "sure" means

It is the chance that the key is right. The app calls a key sure from 0.7 on (`SURE`). In version 1 it was 0.5.

| Final set | Sure | Right when sure | Unrelated key when sure | Right, but shown as not sure |
|---|---|---|---|---|
| Version 1, from 0.5 | 402 of 604 | 79.4% | 8.0% | 89 |
| **Version 2, from 0.7** | **357 of 604** | **82.6%** | 7.3% | 112 |
| Version 1, its 358 surest | 358 of 604 | 82.4% | | |

- **The stricter limit makes the whole difference.** Version 1 would have been just as good with a stricter limit. On set 2, the new formula alone gave 1.7 points more. Here it gave 0.3, among the 232 surest it lost 2.1, and on the open exam it lost 2.6. So the formula isn't proven.
- **The number itself is more honest.** Version 1 promised 73% for its sure keys, and 79% were right. Version 2 promises 85%, and 83% are right.
- **For songs that really are in major, "sure" is still weak:** 19 of 40 are right (version 1: 17 of 45).
- Other limits, on set 2: from 0.6 on, 78% are right, on 64% of the pieces. From 0.8 on, 89%, on 28%.

## A third set: open music

Nobody had used this set for our finder before. The keys come from [FMAKv2](https://zenodo.org/records/12759100) (Stella Wong and Gandalf Hernandez, changed by the authors of STONE, CC BY 4.0). The music comes from the [Free Music Archive](https://github.com/mdeff/fma), 30 seconds of each track. We took only the 530 tracks whose artists allow use in a product that is sold (CC BY, CC BY-SA, CC0 or public domain), out of 5,489. Half of the artists were for trying things out. The other half was a sealed exam, and ran once.

| Open music | Tracks | Right, version 1 | Right, version 2 | Change, with whole artists drawn |
|---|---|---|---|---|
| Sealed exam | 262 by 50 artists | 67.6% | 65.6% | -1.9 (-5.0 to -0.3) |
| For trying out | 268 by 38 artists | 57.1% | 58.2% | +1.1 (0.0 to +2.6) |
| Both | 530 by 88 artists | 62.3% | 61.9% | -0.4 (-1.8 to +0.7) |

- **In the exam, version 2 is a little worse,** above all in minor (69.5% to 65.2%). Nine tracks changed between right and wrong, by 5 artists. In major it is 65.3% and 66.1%.
- **Sure keys:** 74.3% right with version 1 (136 tracks), 75.6% with version 2 (119 tracks). On as many tracks, version 1 has 78.2%. Version 2 promises 81% here, so it says too much on such music.
- **This set is far from house and techno.** Only 10 of the 530 tracks have a tag like that. Three artists made a third of them, and 22 are parts of one work by Bach. So it says little about the music of the owner.

## How it works

1. **Tones.** Each 0.4 seconds of the track become a spectrum: how loud each frequency is. We keep the tones that stand out from their neighbours, from 27 to 3,322 Hz. Each moment counts the same.
2. **Tuning.** If all tones lie a little beside the usual notes, we move them back.
3. **Notes.** We add up how much of the 12 notes there is in each of seven octaves. The octaves overlap. That gives 84 numbers.
4. **Quiet notes.** We take the logarithm of these numbers. A note that is ten times quieter than another then still counts for something. This matters for the third, the note that makes a key major or minor: it is often quiet.
5. **Profiles.** There is one for major and one for minor. They say how much each note speaks for or against a key. We turn them to all 12 notes, and the best of the 24 wins.
6. **How sure.** Two things count: how far the best key is ahead, and how much of the two thirds belongs to it. The thirds are the notes three and four semitones above the tonic. The first belongs to minor, the second to major.

**No key** means fewer than 0.25 clear tones in an average moment. Made-up noise, and drums without a pitch, have at most 0.03, and the poorest of 1,159 real tracks has 0.46.

## How we chose

- **Set 2:** 1,155 pieces from the [Beatport EDM Key Dataset](https://zenodo.org/records/1101082), 375 of them in major. No file name is in both this set and the final one, and we found no copy either.
- **Artists stay apart.** Each piece is judged by profiles made without it, without its artist, and without copies of it. Version 1 was judged with artists mixed. That makes hardly any difference here.
- **Version 1 on set 2:** a score of 73.6, 65.9% right. **Version 2:** 74.1 and 66.2%. The gain is 0.5 points (from -0.2 to +1.1), so chance alone could make it. Its sure keys are right for 84.2% in place of 78.7%, on 46% of the pieces in place of 58%.
- **What helped in version 1:** listening to 0.4 seconds at once instead of 0.8, and tones that stand out only a little.
- **What didn't:** taking overtones away, keeping only tones that last, counting pairs of notes, and a second kind of loudness.
- **The final set was used three times.** Twice with version 1: the first result was 74.1, then a test failed on an ARM processor. For a pure tone, rounding errors counted as more tones, so we leave out everything that is 100 dB below the loudest tone. The second run gave the same keys. Once with version 2, after its code was finished and the plan was written down. No setting was ever chosen with it. For version 2 we used the 84 numbers that were kept from the second run. On set 2, those give the same key as the music for all 1,159 pieces.

### What we tried on 24 December

About 160 ways to decide, all from the same 84 numbers, because we don't fetch the music again.

| Way | Score against the logarithm | |
|---|---|---|
| The logarithm in place of the square root | | **Taken.** 0.7 points better than version 1 with the old labels (+0.1 to +1.4), and as many numbers |
| The best of 121 ways, chosen without the pieces that judge it | 0.0 (-1.1 to +1.0) | No gain. Three points more right in major, one fewer in minor |
| Small neural networks, up to 128 units | up to +0.9, chance can make that | Not taken: 5,738 numbers in place of 170, for a gain that we can't prove |
| Several kinds of major and minor (with the square root) | | 0.1 to 1.3 points worse than version 1 |
| Major made more likely | | Only a trade: 9 points more in major, 6 fewer in minor, and a lower score |
| Learning also from open music | 0.0 | No help |
| Learning only from open music | -6.8 | Too different from dance music |

**The limit is in the 84 numbers.** Of 377 pieces in major, 151 were never right in 30 different answers. In minor pieces, the major third is as strong as the minor third (7.7% and 7.3% of all notes). One reason can be the overtones of the tonic: the fifth one is a major third. We didn't test that. So the next step for major is a better ear, from the sound to the 84 numbers, and that needs music that we may use.

## Rules 2, 3 and 4

**Rule 3 is broken, on real music and on made-up music.** On real music it is worse: 40 cents change the key of 10 to 15% of the tracks, and 20 cents already of 5%. Rule 2 holds. Rule 4 holds, but only just: before the octaves overlapped, it was 90%.

On real music, **measured with version 1:** the 1,159 pieces of set 2, each one changed and heard again. "Sure" counts those that were sure before. We didn't fetch the sound again for version 2, so nobody knows these numbers for it. On made-up music, version 2 is slightly worse here.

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
- **Rule 3:** with one loud low note, as in techno and tuned drums, 62 of 428 songs change their key within 40 cents, mostly between major and minor. The other five kinds of songs: 11 of 1,080. (Version 1: 59 and 6.)
- **Rule 4:** 59 of 1,575 songs miss (3.7%). (Version 1: 53.)

**Why:** many real tracks are a little out of tune by themselves, 5% of them more than 18 cents too low. Another 40 cents bring them near the middle between two notes, or past it, and then the next semitone is really nearer. But that isn't all: when the track stays within 40 cents in total, 2 to 4% still change.

We didn't change version 1 after these tests, because we had already seen the final set. Version 2 doesn't touch the tuning.

## Where it fails

- **Major.** Of the 93 major pieces in the final set, 40.9% are right, against 72.4% in minor. A quarter get the minor key on the same note. S-KEY (31.2%) and libKeyFinder (36.6%) are no better there.
- **Techno, and drum and bass:** a score of 64 and 65 with version 1. The best is deep house, with 85.
- **Tuned drums,** also in made-up music: in major only 34 of 180 are right, in minor all 180. The others, major and minor, of 180 each: techno 164 and 180, a melody 128 and 149, a break in another key 172 and 178. House piano, a detuned synth and a pad: all. Together 2,265 of 2,520 are right (version 1: 2,251).
- **A drum track can get a key.** A kick that falls to about 50 Hz, with hats and claps, got one in 12 of 12 songs, and we are "sure" of 2 of them (0.79 and 0.84). The rules allow it, because such a kick has a pitch. But the owner would see a key where there is no music.
- **Rule 1 is broken in one odd case.** We add left and right. Notes that are upside down on one side cancel out, and there is no key.
- **Chords that fit two keys.** E minor, C, G and D are G major as much as E minor. One note alone has no major or minor at all: we say its minor key. We aren't sure of a pure tone between 110 and 208 Hz, but with four overtones 24 of 84 notes were "sure".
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

**Our profiles now come from labels with a known licence.** Version 1 learned from the GiantSteps MTG key set on GitHub, which names no licence. Its author published the same 1,486 pieces as the [Beatport EDM Key Dataset](https://zenodo.org/records/1101082), under CC BY-SA 4.0. That licence allows a product that is sold, when we name the author. We learned again from those labels. Of the 1,159 pieces that version 1 used, 1,125 have the same key there and 6 have another one. 24 have several keys, and we take the first. 4 are neither major nor minor, or have no clear key, and we left them out. This costs 0.1 points on the development set, which chance alone can make. The exact source is in [SOURCES.md](../key/SOURCES.md).

**What stays open:** "SA" means that a changed version of the data must have the same licence. We ship 173 numbers calculated from it, and no music or labels. If somebody calls those numbers a changed version, the table must be under CC BY-SA 4.0 too. The rest of the app stays MIT. The sound belongs to the shop and its artists. We don't ship it, and only counted notes in it. This is no legal advice.

## Do it again

Everything over many tracks ran on GitHub's machines. The music stays out of git. The script `audio_dl.sh` in each set downloads its files.

```sh
cd research/library
# A list for set 2 and one for the final set. For our profiles, we then put the keys of the openly licensed version
# (Beatport-EDM-Key-Dataset.xlsx, column main_key, the first key of several) in place of those in sums.tsv.
awk -F'\t' '$3+0==2 && $2 ~ /^[A-G]#? (major|minor) *$/ {print $1".LOFI\t"$2}' MTG/annotations/annotations.txt > mtg.tsv
for f in GS/annotations/key/*.key; do printf '%s\t%s\n' "$(basename $f .key)" "$(tr -d '\r\n' < $f)"; done > gs.tsv
# The profiles, rules 2 to 4, and the result
cargo run --release -p library-key --example sums -- MTG/audio mtg.tsv 4 > sums.tsv
# artists.tsv: the name of each track, a tab, and its artists, from the same table
python key/profiles.py artists.tsv sums.tsv
cargo run --release -p library-key --example exam -- MTG/audio mtg.tsv --threads 4 --rules
cargo run --release -p library-key --example exam -- GS/audio gs.tsv --threads 4 --answers ours.txt
# Without music, from the numbers alone
cargo run --release -p library-key --example exam -- --sums sums.tsv
# The others, outside the repo, each with its own standard settings
keyfinder-cli FILE.mp3
python -c "import sys, essentia.standard as e; print(e.KeyExtractor(profileType='edmm')(e.MonoLoader(filename=sys.argv[1])()))" FILE.mp3
skey FILE.mp3 --device cpu
```
