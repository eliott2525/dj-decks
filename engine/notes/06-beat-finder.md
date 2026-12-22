# How we find the tempo and the beats

The code is in [`engine/beat-finder`](../beat-finder/src/lib.rs). It uses no AI and no other library. It doesn't find the first beat of a bar yet.

## How it works

1. **Loudness.** The track becomes one number per millisecond, for the low sounds, for everything up to 800 Hz, and for the whole sound.
2. **Likely tempos.** Each moment where it gets louder goes into one long curve. A Fourier transform of the whole curve gives the eight tempos that fit it best.
3. **Grids.** For each of these tempos, we try up to six places for the first beat. Each grid moves until as many drum starts as possible lie on it, within 4 ms.
4. **The best grid** has the most and the loudest drums on it.
5. **The start of the kick.** The grid moves from the loudest rise to the start of the attack. For that we take the middle of all beats, so other sounds don't count.
6. **Round tempos.** Most dance music is made at a whole tempo, a half, or one decimal. If such a number moves no drum by more than 2.5 ms over the whole track, we take it.

**The tempo is always from 90 to 180.** The same beats fit 70 and 140, and the sound alone can't say which one a DJ would write. So 70 comes out as 140, and 190 as 95. The buttons "Half" and "Double" change it.

**"No steady tempo"** is an answer too. We count the drums exactly on the grid, and compare them with the number that chance would put there. The track is also cut into eight parts. When more than three of them don't fit, the tempo changes on the way.

**"Not sure"** means that a second grid fits nearly as well, that the drums are not very sharp, or that a part of the track doesn't fit.

## What we measured

Each made-up track lasts 5 to 8 minutes. Tempo, attack, bass, hats, swing, intro, break, volume and file rate are random. We never looked at these seeds while building. "Right" means that every kick and snare on a beat, and the last beat of the track, are less than 5 ms from the grid.

| Test | Result |
|---|---|
| 200 made-up tracks with a steady tempo | 178 right. 2 at most 6.3 ms late, both with a kick that takes 10 ms to get loud. 20 wrong, and all 20 said "not sure" |
| 100 made-up tracks of people who play without a click | 100 times "no steady tempo" |
| 100 real pieces of 2 minutes from the public [GiantSteps tempo set](https://github.com/GiantSteps/giantsteps-tempo-dataset), kept apart until the end | 78 right tempos, 22 of them "sure". 7 wrong ones, 1 of them "sure". 15 times "no steady tempo" |
| Time for one made-up track, on one core of a GitHub machine | 0.43 s at most |

The real set only gives a rough tempo. So there, right means within 3% of it, or of its half or double. It doesn't show whether the grid lies on the kicks.

The two exams can be run again:

```sh
cargo run --release -p beat-finder --example exam -- random 1000 1200
cargo run --release -p beat-finder --example exam -- live 1000 1100
```

## Where it fails

- **Drum and bass and broken beats with a loud bass between the beats.** The tempo is right, but the grid is on the bass. Most of the 20 wrong tracks are like this. They are harder than most real music, because the bass is as loud as the kick.
- **A tempo of 3/4, 4/3 or 3/2.** Rare, mostly in drum and bass and broken beats. One real piece came out at 3/2 and said "sure".
- **Rough or soft drums, mostly in drum and bass and dubstep.** Many right answers come with "not sure", and some tracks get no answer.
- **Kicks that get loud slowly, under a loud bass.** The grid can be up to 7 ms late.
