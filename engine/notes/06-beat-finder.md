# How we find the tempo and the beats

[`engine/beat-finder`](../beat-finder/src/lib.rs) finds the tempo and the exact place of the beats. It uses no AI. [`engine/bar-finder`](../bar-finder/src/lib.rs) listens to the track with an AI model, [Beat This!](https://github.com/CPJKU/beat_this). The model helps to choose the grid, and it knows the first beat of the bar. Without the file of the model, everything else still works.

## How it works

1. **Loudness.** The track becomes one number per millisecond, for the low sounds, for everything up to 800 Hz, and for the whole sound.
2. **Likely tempos.** Each moment where it gets louder goes into one long curve. A Fourier transform of the whole curve gives the eight tempos that fit it best.
3. **Grids.** For each of these tempos, we try up to six places for the first beat. Each grid moves until as many drum starts as possible lie on it, within 4 ms.
4. **The best grid** has the most and the loudest drums on it.
5. **The start of the kick.** The grid moves from the loudest rise to the start of the attack. Only a sound that at least 6 of 10 beats have counts. So notes at random moments don't count, and neither does a snare that begins early on every second beat.
6. **Round tempos.** Most dance music is made at a whole tempo, a half, or one decimal. If such a number moves no drum by more than 2.5 ms over the whole track, we take it.

**The tempo is always from 90 to 180.** The same beats fit 70 and 140, and the sound alone can't say which one a DJ would write. So 70 comes out as 140, and 190 as 95. The buttons "Half" and "Double" change it.

**"No steady tempo"** is an answer too. We count the drums exactly on the grid, and compare them with the number that chance would put there. The whole track is also cut into parts of at least 32 beats: 8 in a short piece, 16 from about 4 minutes on. When more than three of eight don't fit, the tempo changes on the way.

**"Not sure"** means that a second grid fits nearly as well, that the drums are not very sharp, or that a part of the track doesn't fit. It stays in the beats file until the owner corrects the beats or presses "Save beats".

**The lines come first.** The window shows the grid of the finder alone after about a second. The model goes on listening, and then the strong lines come. When the model chooses another grid, the window says so. Only this last answer is saved. If the owner corrects the beats in between, the correction stays.

**A track that has a beats file** isn't searched again, with one exception: the deck found the beats, and the model has never listened to this track. Its file comes from an older version, or the file of the model was missing. Once the model is there, the window shows these beats at once, and searches again. The file says who the beats come from, so this happens only once. Beats of the owner are never replaced.

## How the model helps

The model says 50 times a second how likely a beat is, and how likely the first beat of a bar is. Its times are only good to about 20 ms, so it never moves a grid.

1. **The best grid.** The score of each grid is multiplied by how well it fits the beats that the model heard. Half and twice as many beats count as the same grid.
2. **Soft drums.** When the model agrees with at least 85% of the grid, softer drums are enough for an answer. It then says "not sure".
3. **A doubt.** The model can choose a grid that has far fewer or softer drums than the one we would take alone. When it has less than three eighths of its score, the window says "not sure".
4. **The first beat of the bar.** Over the whole track, we count which of the four beats the model calls the first one. It is "not sure" when the second one gets more than 30% of the votes of the best one, or when another beat clearly wins in one of eight parts of the track.
5. **Other bars.** When 3, 5 or 7 beats fit better than 4, the window says so and draws no strong lines.

The file has 83 MB. It comes from [beat-this-rs](https://github.com/danigb/beat-this-rs), with the MIT licence. We run it with the library [`rten`](https://github.com/robertknight/rten). Our picture of the sound for the model differs from the one of the authors by at most 0.0006, on a scale that goes up to 8.6.

## What we measured

Each made-up track lasts 5 to 8 minutes. Tempo, attack, bass, hats, swing, intro, break, volume and file rate are random. The real pieces last 2 minutes and come from the public [GiantSteps tempo set](https://github.com/GiantSteps/giantsteps-tempo-dataset). Each group of made-up tracks was new when we counted it with that version, with one exception, told below the table.

| Tracks | Model | Right | Late | Wrong and "sure" | Wrong and "not sure" | No tempo |
|---|---|---|---|---|---|---|
| 200 made-up, 1000 to 1199 | without | 178 | 2 | 0 | 20 | 0 |
| | with | 190 | 3 | 1 | 6 | 0 |
| 200 made-up, 1200 to 1399 | without | 173 | 1 | 4 | 22 | 0 |
| | with | 189 | 2 | 4 | 5 | 0 |
| 200 made-up, 1400 to 1599 | without | 183 | 1 | 4 | 12 | 0 |
| | with | 193 | 3 | 1 | 3 | 0 |
| **200 made-up, 1600 to 1799, after the repairs** | without | 182 | 2 | 2 | 14 | 0 |
| | with | 197 | 2 | 0 | 1 | 0 |
| 200 made-up of the attacker, 5000 to 5199, after the repairs | without | 192 | 0 | 3 | 5 | 0 |
| | with | 198 | 1 | 0 | 1 | 0 |
| 100 made-up, people without a click, after the repairs | without | | | | | 100 |
| | with | | | | | 100 |
| 100 real pieces, before the repairs | without | 78 | | 1 | 6 | 15 |
| | with | 85 | | 0 | 3 | 12 |
| The same 100, after the repairs | without | 72 | | 1 | 6 | 21 |
| | with | 82 | | 0 | 3 | 15 |

- **Right** means for made-up tracks that every kick and snare on a beat, and the last beat of the track, are less than 5 ms from the grid. **Late** means less than 10 ms. For people without a click, "no tempo" is the right answer.
- **The real set only gives a rough tempo.** There, right means within 3% of it, or of its half or double. It doesn't show whether the grid lies on the kicks.
- **"Sure" is not a promise.** Without the model, 13 of these 1000 made-up tracks were wrong and "sure", and with it 6. Before the repairs, the finder alone had 9 wrong ones on the tracks of the attacker, and 4 of them were "sure".
- **The repairs cost a few answers.** Of the 100 real pieces, 3 more now get no tempo with the model, and 6 more without it.
- **The exception:** the first exam with the model had 3 answers that were wrong and "sure". It had lost the rule that a close second grid is a doubt. We put the rule back, and then took the second group of 200 new tracks to check it.

**The attacks.** Someone who didn't build the finder looked for tracks where it is wrong and "sure". We put each fault into the same 140 tuning tracks, and ran the finder without the model. Because we chose the repairs on these tracks, new ones can do worse.

| 140 tracks with | Wrong and "sure" before | After |
|---|---|---|
| Another tempo in the last 18 to 40 seconds | 60 | 0 |
| Another tempo in the first 18 to 40 seconds | 30 | 0 |
| A part of a beat cut out | 31 | 5 |
| A snare that begins before the kick | 31 | 2 |
| A loud plucked bass between the kicks | 66 | 60 |

Without any fault, 94 of the 140 are right and "sure", and before it was 100.

**The first beat of the bar**, with the full model:

| Tracks | "Sure" and right | "Sure" and wrong | "Not sure" and right | "Not sure" and wrong | No answer |
|---|---|---|---|---|---|
| 384 made-up with a good grid, 1000 to 1399 | 293 | 3 | 82 | 6 | 0 |
| 196 made-up with a good grid, 1400 to 1599 | 153 | 0 | 42 | 1 | 0 |
| 199 made-up with a good grid, 1600 to 1799 | 154 | 0 | 44 | 1 | 0 |
| 223 real pieces of 30 seconds, kept apart | 168 | 8 | 28 | 17 | 2 |

The real pieces come from [the data of Beat This!](https://zenodo.org/records/13922116) (CC BY 4.0): the part called GTZAN, that the model was not trained on. People wrote down the first beats. We took the pieces with a steady tempo and four beats in a bar, chose the limit for "sure" on one half, and counted the other half. The grid came from the people here, so this only tests the count.

### The size of the model

There is also a small one, of 10 MB. It needs half the time. We took the full one, because a correct first beat matters more than any other result, and the model only runs in the Mac app that prepares tracks, never in the deck.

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

Without the model, it takes 0.3 s.

**While the sound plays.** We ran the playing test of the window 12 times with the model at work next to it, and 12 times alone. 2 and 3 of them had no late block. So the model made no difference that we could see, but this shared Mac is too unsteady to prove it.

The exams can be run again. Without `--model`, they show the finder alone:

```sh
cargo run --release -p bar-finder --example exam -- random 1000 1200 --model beat_this.onnx
cargo run --release -p bar-finder --example exam -- live 1000 1100 --model beat_this.onnx
cargo run --release -p bar-finder --example exam -- music FOLDER --model beat_this.onnx
```

## Where it fails

- **A loud plucked bass between the kicks.** The grid can lie on the bass, and still be "sure". A doubt that catches it would also make 5 to 20 of the 94 "sure" tracks above unsure. So we left it, and [a test](../beat-finder/tests/break_beats.rs) that is turned off shows the fault.
- **A piece cut out of the track.** 5 of 140 were still wrong and "sure".
- **Half a beat off, in drum and bass or broken beats.** Without the model, this can be "sure".
- **A tempo of 5/4, 3/4, 4/3 or 3/2.** In these exams it always said "not sure".
- **The wrong side of a bass.** Before the repairs, a loud bass could move the grid by 10 to 65 ms, and the window could still say "sure". On 800 tracks that we had already looked at, the finder alone had 14 grids that were 10 to 30 ms off, and now it has none. With the model, the last 400 made-up tracks had none either. Bigger errors can still happen.
- **Drum and bass: the first beat of the bar.** On the tracks 1000 to 1399, all 9 wrong first beats are in drum and bass.
- **Rough or soft drums.** More than two thirds of the right real pieces still say "not sure".
- **Kicks that get loud slowly, under a loud bass.** The grid can be up to 7 ms late.
- **Bars of 3, 5 or 7 beats** get no strong lines.
