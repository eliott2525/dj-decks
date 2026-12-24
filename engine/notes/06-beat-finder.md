# How we find the tempo and the beats

[`engine/beat-finder`](../beat-finder/src/lib.rs) finds the tempo and the exact place of the beats. It uses no AI. [`engine/bar-finder`](../bar-finder/src/lib.rs) listens to the track with an AI model, [Beat This!](https://github.com/CPJKU/beat_this). The model helps to choose the grid, and it knows the first beat of the bar. Without the file of the model, everything else still works.

## How it works

1. **Loudness.** The track becomes one number per millisecond, for four ranges: up to 150 Hz, up to 800 Hz, up to 4 kHz, and above. Silence at the start and the end is cut off first.
2. **Likely tempos.** Each moment where it gets louder goes into one long curve. A Fourier transform of the whole curve gives the eight tempos that fit it best.
3. **Grids.** For each of these tempos, we try up to six places for the first beat. Each grid moves until as many drum starts as possible lie on it, within 4 ms.
4. **The tempo** comes from the grid with the most and the loudest drums on it. Another tempo that scores nearly as well stays in the race.
5. **The place of the beats.** A bass between the kicks can be louder than they are. So [seven witnesses](../beat-finder/src/rhythm.rs) choose between the grids that are left. We add them up.
6. **The start of the kick.** The grid moves from the loudest rise to the start of the attack. Only a sound that at least 6 of 10 beats have counts. So notes at random moments don't count, and neither does a snare that begins early on every second beat.
7. **Round tempos.** Most dance music is made at a whole tempo, a half, or one decimal. If such a number moves no drum by more than 2.5 ms over the whole track, we take it.

The witnesses of step 5:

| Witness | It speaks for a grid when |
|---|---|
| Loudness | the drums on it are loud |
| New parts of the track | they begin on it |
| New parts, half a beat later | they don't begin there |
| The backbeat | every second beat has more high sound, as a snare or a clap has |
| The same sound | the low wave is the same on each beat. A kick is, and a bass changes its notes |
| The sixteenths beside the beats | little happens there |
| The AI model, if it listened | it heard beats there |

Most of these ideas come from [how others find the beats](09-how-others-find-the-beats.md). We fitted how much each witness counts to about 2500 tracks with known beats. No track of the exams below is one of them.

**The tempo is always from 90 to 180.** The same beats fit 70 and 140, and the sound alone can't say which one a DJ would write. So 70 comes out as 140, and 190 as 95. The buttons "Half" and "Double" change it.

**"No steady tempo"** is an answer too. We count the drums exactly on the grid, and compare them with the number that chance would put there. We also look at each stretch of 16 beats alone. It [misses the grid](../beat-finder/src/moved.rs) when its beats have lost their usual drums, and new drums sound beside them. A break only loses drums, so it is no miss. We compare each stretch with the usual drums of the track, and with its own ones too, so a soft intro at another tempo is a miss as well. When more than a quarter of the track misses the grid, there is no steady tempo.

**"Not sure"** means one of these:

- The drums are not very sharp.
- The witnesses like another place for the beats nearly as well.
- One stretch of the track misses the grid.
- Another tempo has much louder drums on its grid.
- The AI model doesn't agree with the grid, or the other witnesses would choose another one than the model.

It stays in the beats file until the owner corrects the beats or presses "Save beats".

**The lines come first.** The window shows the grid of the finder alone after about a second. The model goes on listening, and then the strong lines come. When the model chooses another grid, the window says so. Only this last answer is saved. If the owner corrects the beats in between, the correction stays.

**A track that has a beats file** isn't searched again, with one exception: the deck found the beats, and the model has never listened to this track. Its file comes from an older version, or the file of the model was missing. Once the model is there, the window shows these beats at once, and searches again. The file says who the beats come from, so this happens only once. Beats of the owner are never replaced.

## How the model helps

The model says 50 times a second how likely a beat is, and how likely the first beat of a bar is. Its times are only good to about 20 ms, so it never moves a grid.

1. **The best grid.** How well a grid fits the beats that the model heard counts for the tempo and for the place of the beats. Half and twice as many beats count as the same grid.
2. **Soft drums.** When the model agrees with at least 85% of the grid, softer drums are enough for an answer, and so is a track where some parts miss the grid. It then says "not sure".
3. **The first beat of the bar.** Over the whole track, we count which of the four beats the model calls the first one. It is "sure" when all of these are true:
   - The second-best beat has less than 40% of the votes of the best one.
   - The count doesn't move on the way: no cut into two parts, and no piece of the track, gives another beat many more votes.
   - The model is at least 98% certain in the clearest quarter of the bars.
4. **Other bars.** When 3, 5 or 7 beats fit better than 4, the window says so and draws no strong lines.

The file has 83 MB. It comes from [beat-this-rs](https://github.com/danigb/beat-this-rs), with the MIT licence. We run it with the library [`rten`](https://github.com/robertknight/rten). Our picture of the sound for the model differs from the one of the authors by at most 0.0006, on a scale that goes up to 8.6.

## What we measured

**Before** is the finder of commit `61c5302`, and **now** is the one of `0ebce7c`, both from 2026-12-23. They answered the same tracks. Nobody who changed the finder had seen these tracks, or any single answer on them. We counted once, after the last change.

### Made-up tracks

We calculate these ourselves, so we know each kick to the millisecond. The harder ones come from [someone who hadn't read how the finder works](../beat-finder/tests/hard/mod.rs).

| Tracks | Model | | Right | Of these "sure" | **Wrong and "sure"** | Wrong and "not sure" | No answer |
|---|---|---|---|---|---|---|---|
| 720 harder ones | without | before | 570 | 306 | 38 | 98 | 14 |
| | | **now** | 649 | 447 | 7 | 56 | 8 |
| | with | before | 689 | 435 | 3 | 15 | 13 |
| | | **now** | 701 | 552 | 4 | 8 | 7 |
| 200 plain ones | without | before | 186 | 135 | 3 | 11 | 0 |
| | | **now** | 187 | 134 | 0 | 13 | 0 |
| | with | before | 196 | 175 | 0 | 4 | 0 |
| | | **now** | 198 | 168 | 0 | 2 | 0 |
| 60 people without a click | both | both | 60 | 0 | 0 | 0 | 0 |

- **Right** means that the kicks and snares on the beats, and the last beat of the track, are less than 10 ms from the grid. With the model, 9 of the 844 right grids of today are more than 5 ms off.
- **Cut tracks** have a piece cut out, or a change of tempo, so no single grid fits. There, and for people without a click, "not sure" or no answer counts as right.

Without the model, by kind of difficulty, 80 tracks each:

| What is hard | Right before | Now | Wrong and "sure" before | Now | Half a beat off before | Now |
|---|---|---|---|---|---|---|
| A plucked bass between the kicks | 53 | 67 | 13 | 0 | 18 | 10 |
| Few kicks on the beat, many between | 32 | 63 | 12 | 0 | 27 | 9 |
| Loud hats, claps or chords between the beats | 69 | 77 | 5 | 0 | 10 | 3 |
| Drum and bass | 63 | 69 | 1 | 0 | 4 | 1 |
| Long parts without drums, or without anything | 65 | 76 | 0 | 0 | 5 | 0 |
| Drums that come in late or slowly | 75 | 76 | 0 | 0 | 0 | 0 |
| A first beat that is hard to tell | 69 | 74 | 2 | 2 | 7 | 3 |
| Cut tracks | 74 | 75 | 4 | 4 | 2 | 0 |
| Nothing | 70 | 72 | 1 | 1 | 7 | 4 |

### Real recordings

They come from [public sets with known beats](../compare/beats/README.md).

| Tracks | Model | | Right | Of these "sure" | **Wrong and "sure"** | Wrong and "not sure" | No answer |
|---|---|---|---|---|---|---|---|
| 79 with known beats | without | before | 48 | 18 | 3 | 12 | 16 |
| | | **now** | 53 | 28 | 1 | 10 | 15 |
| | with | before | 65 | 34 | 0 | 5 | 9 |
| | | **now** | 65 | 42 | 0 | 6 | 8 |
| 50 with a known tempo | without | before | 37 | 12 | 0 | 1 | 12 |
| | | **now** | 37 | 14 | 0 | 1 | 12 |
| | with | before | 42 | 13 | 0 | 0 | 8 |
| | | **now** | 43 | 21 | 0 | 0 | 7 |

- **Only the 14 recordings of drum machines have known kicks.** For the others, right means that the grid is on the beats that people wrote down. For the 50 pieces with a known tempo, it only means that the tempo is right within 3%. It doesn't show whether the grid lies on the kicks.
- 7 of the 79 have no steady tempo. There, "not sure" or no answer counts as right.
- **79 recordings are few.** One or two answers more or less can be luck.
- The model was trained on recordings of three of these sets, so its answers there can be better than on new music.

### The first beat of the bar

With the model. We only count tracks with a right grid.

| Tracks | | "Sure" and right | **"Sure" and wrong** | "Not sure" and right | "Not sure" and wrong | No answer |
|---|---|---|---|---|---|---|
| 720 harder made-up ones | before | 457 | 6 | 139 | 31 | 0 |
| | **now** | 477 | 8 | 130 | 31 | 0 |
| 200 plain made-up ones | before | 150 | 0 | 43 | 3 | 0 |
| | **now** | 164 | 0 | 31 | 3 | 0 |
| 79 real recordings | before | 40 | 0 | 11 | 3 | 4 |
| | **now** | 41 | 0 | 10 | 3 | 4 |
| 237 real pieces, only for the count | before | 177 | 10 | 34 | 12 | 2 |
| | **now** | 178 | 11 | 30 | 13 | 4 |

- **On real music, "sure" didn't get better.** The model is sure and wrong in 11 of 189 of the last group. The new rule only helped to be sure more often on made-up tracks.
- The last group has [only pictures of the real sound](../compare/beats/README.md#real-music-for-the-first-beat-only). The beats came from the people who wrote them down, so these pieces test the count and not the grid. The model was not trained on them.

### The attacks

Two people who didn't build the finder looked for tracks where it is wrong and "sure", in three rounds. After each round we repaired what was serious. We made new tracks of the same kinds for the last count, without the model:

| Tracks | | Before | After the witnesses came | Now |
|---|---|---|---|---|
| 750 songs, most with a part that is moved, cut out, soft or at another tempo | Wrong and "sure" | 72 | 146 | 57 |
| 204 songs with a part at a far tempo, from the last round | Wrong and "sure" | 81 | 68 | 40 |
| 228 songs with strange breaks and intros, but one good grid | Wrong and "sure" | 1 | 2 | 0 |
| | Right and "sure" | 126 | 181 | 173 |

The middle column shows why we attack more than once. The witnesses made more grids "sure", also wrong ones that the old finder had doubted for other reasons.

### The size of the model

There is also a small one, of 10 MB. It needs half the time. We took the full one, because a correct first beat matters more than any other result, and the model only runs in the Mac app that prepares tracks, never in the deck. These numbers are older than the ones above. The rule for "sure" has changed since then, but not what the model hears.

| | Full model | Small model |
|---|---|---|
| Right grids, 200 made-up tracks, 1400 to 1599 | 193 | 195 |
| Wrong first beats on these | 1 | 12 |
| Right first beats, 440 real pieces | 390 | 382 |

### Time

**Time and memory** for a track of 6 minutes, on GitHub's Mac (M1):

| | One thread | Two threads, as in the window | Most memory |
|---|---|---|---|
| Full model, pieces of 15 seconds | 24.5 s | 17.5 s | 545 MB |
| Full model, pieces of 30 seconds | 38.6 s | 28.9 s | 823 MB |
| Small model, pieces of 15 seconds | 11.6 s | 7.7 s | 471 MB |

Without the model, the finder needs 0.24 s on our server for a track of 5 to 8 minutes, with one thread. Before, it was 0.17 s. The slowest of 10 tracks took 0.31 s, and 0.21 s before. The most memory of the whole exam stayed the same, 300 MB. For a mix of 41 minutes, the finder took 133 MB besides the track, and 99 MB before. We measured that mix before the last two repairs. Nobody has measured any of this on a Raspberry Pi.

**While the sound plays.** We ran the playing test of the window 12 times with the model at work next to it, and 12 times alone. 2 and 3 of them had no late block. So the model made no difference that we could see, but this shared Mac is too unsteady to prove it.

### Do it again

Without `--model`, the exam shows the finder alone. Tracks are only held out until somebody looks at the single answers. So the next count needs new numbers.

```sh
cd engine
cargo run --release -p bar-finder --example exam -- hard held-out 0 80 --model beat_this.onnx --table after.tsv
cargo run --release -p bar-finder --example exam -- random 2000 2200 --model beat_this.onnx
cargo run --release -p bar-finder --example exam -- live 1000 1060 --model beat_this.onnx
cargo run --release -p bar-finder --example exam -- files WORK/rwc-held --model beat_this.onnx
cargo run --release -p bar-finder --example exam -- compare before.tsv after.tsv
```

[`beat-exam.sh`](../beat-exam.sh) runs the made-up ones on the machines of GitHub, and brings back what the model heard. With that, another exam takes only a few minutes.

## Where it fails

Without the model, unless it says otherwise.

- **A part that comes a quarter or a half of a beat late.** Its drums then lie on our sixteenths, and the finder takes them for part of the pattern. In the last attack, 20 of 55 songs with 32 such beats were wrong and "sure". This got worse: before, it was 14.
- **A part at exactly 3/4, 4/5, 5/4 or 4/3 of the tempo.** Some of its beats lie on our lines too. In the last attack, 22 of 48 such songs were wrong and "sure".
- **Other cuts and changes of tempo.** Of the 80 held-out cut tracks, 4 are wrong and "sure", as before. With the model it is 3, and 2 before.
- **A tempo of 5/4 or 3/2 of the right one.** This is wrong and "sure" in 2 of the 720 harder tracks.
- **A plucked bass between the kicks.** On the held-out tracks no such grid is "sure" and wrong any more, but 10 of 80 are half a beat off and "not sure". A bass that is much louder than the kick can still win. Among the real recordings, one song is half a beat off and "sure".
- **Broken beats.** 17 of the 80 held-out tracks with few kicks on the beat got a wrong grid, all "not sure". With the model it is 1.
- **A hat that begins 8 to 12 ms before the kick, on most beats.** The grid can lie on the hat. With the model, 1 of the 720 harder tracks is 13 ms early and "sure".
- **An old record that slows down a little at its end**, and a soft intro that is played by hand. Some of them stay "sure".
- **Right grids that are "not sure".** Reggae with one kick in the bar, techno with hand drums, breaks with triplets in the bass, and hip-hop with a late snare often get this answer. So do 18 of the 46 real recordings with a right grid.
- **No answer.** This happens to 12 of the 50 real pieces with a known tempo, and with the model to 7.
- **The first beat of the bar in real music.** The model is sure and wrong in 11 of the 237 pieces.
- **Kicks that get loud slowly, under a loud bass.** The grid can be a few milliseconds late.
- **Bars of 3, 5 or 7 beats** get no strong lines.
