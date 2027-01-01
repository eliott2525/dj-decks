# Why a loop can sound rough

**Use [10 ms](../../DECISIONS.md#d-062), ending on the beat.** The owner chose it by ear. Let the two volumes add up to one.
Our score had said 40 ms, and 50 ms second.
Both leave a kick on the beat whole. The drawing already avoids a click above 3 kHz.
Lower down, a sudden change of bass can make a thump. A chord can also die faster than it does in the track.
Those are guesses about what the DJ heard. The two blind tests below decided.

## What the owner heard

**The first blind test says the opposite.** On a track of 124 BPM, a loop of four beats, later laps, from 1 to 5:

| Clip | Owner | Our score had said |
|---|---:|---|
| The drawing, 10 ms | 5 | Worse than 40 ms |
| No jump, as a check | 4 | Perfect |
| Our engine, 40 ms | 2 | Best |
| Mixxx 2.4, below 1 ms | 1 | |
| OpenDeck, a cut | 1 | |

40 ms is a third of a sixteenth note at 124 BPM. During that time two places of the track sound together, and the groove before the beat gets blurred.
The score below looks for edges, dips and thumps. It doesn't know what a rhythm is. Don't use it to choose a length.

**The second blind test agrees with the first.** Our engine at five lengths, on a loop of four beats from a song that the owner knows:

| Clip | Owner |
|---|---:|
| 5 ms | 5 |
| 10 ms | 5 |
| 15 ms | 5 |
| No jump, as a check | 4 |
| 20 ms | 3 |
| 40 ms | 3 |

So up to 15 ms a jump sounds as good as no jump, and from 20 ms on it can be heard. The engine uses 10 ms, in the middle of the good ones.
This is one person and one song in each test. The length stays a setting, so another song can still change it.

## What we measured

These are joins of two lists of numbers at 44.1 kHz, before the rest of the player.
Each cell gives **worst / mean**. Lower is better. Zero means no extra edge we could measure.
“First” is a late Loop out. “Laps” is every planned return.

| Music | Laps 40 ms | Laps 50 ms | Laps drawing | First 40 ms | First 50 ms | First drawing |
|---|---:|---:|---:|---:|---:|---:|
| Drawing | 2.18/0.80 | 1.85/0.74 | 3.46/0.98 | 1.15/0.46 | 1.01/0.40 | 2.29/0.91 |
| 55 Hz bass | 4.89/1.78 | 4.92/1.73 | 7.07/3.04 | 4.89/1.75 | 4.90/1.71 | 7.12/2.86 |
| Pad | 2.44/1.54 | 2.53/1.57 | 4.61/3.92 | 2.91/1.60 | 3.07/1.71 | 4.55/3.63 |
| Sliding voice | 3.32/2.20 | 3.26/2.17 | 3.02/2.53 | 3.47/1.88 | 3.41/1.90 | 3.20/2.57 |
| Long kick | 1.78/0.39 | 1.66/0.33 | 5.36/0.77 | 0.69/0.11 | 0.77/0.11 | 3.77/0.58 |
| Full mix | 3.22/1.14 | 3.28/1.19 | 4.74/2.01 | 2.85/0.77 | 3.12/0.77 | 3.36/1.68 |
| Quiet break | 1.38/0.96 | 1.42/0.94 | 3.03/2.24 | 2.10/1.04 | 2.27/1.08 | 3.00/2.18 |
| Funk | 2.72/0.97 | 2.37/0.92 | 5.30/1.50 | 3.05/0.68 | 3.10/0.84 | 4.60/1.55 |
| Electronica | 1.28/0.75 | 1.33/0.81 | 2.14/0.91 | 2.44/0.94 | 2.73/1.00 | 3.78/1.65 |
| EDM | 1.92/1.40 | 1.69/1.17 | 5.37/2.73 | 1.84/0.48 | 1.73/0.46 | 4.56/1.25 |

The [drawing](../../chapters/02-the-sound-engine/reading.html) runs at 124 BPM.
We repeated its calculation with fixed noise for the hat and clap, starting at bar 10.
The other six sounds we made include a mix where the kick turns down the bass and voices.
We also measured three recordings by Kevin MacLeod under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The links at the end lead to the originals. We mixed them down to mono and estimated the beat from repeated rises in level.

Each piece has loops of half a beat, one beat, four and sixteen. Both marks move together by 0, ±5 or ±20 ms.
The first jump is separate. We put the marks on the grid and started blending 1, 20, 60, 120 or 200 ms after the end.
We skipped 200 ms for half beats because the next jump can already be due.
The new reading is always one loop behind the old one.

## The choice

We tried 5, 10, 15, 20, 25, 30, 40, 50 and 60 ms. The two volumes added to one, or their squares added to one,
or we used [how alike the two sounds are](https://www.dafx.de/paper-archive/details/gUO-U6xEDk0Z_m4S-PivJQ) to move between those rules.
We limited similarity to 0 through 1 so opposite waves never cause a large boost.
We also tried blending the bass below about 140 Hz for the full time and the rest for the last third.
The drawing uses a 10 ms cosine. The other curves start from the same S shape as our [winner](../core/src/fade.rs).
The winner needs two reads, two multiplies and one addition per channel during the blend. The volumes are ready before play.

The final scores were 3.62 for 40 ms, 3.63 for 50 ms and 5.39 for the drawing.
The best scores with similarity, split bass and equal power were 5.17, 5.69 and 7.62.
The gap between 40 and 50 ms is small. On the drawing's track, 50 ms wins.

On one beat of the drawing, the extra sound in the most affected band fell from 10.51 to 2.75 dB on our scale.
But the fastest drop in a band rose from 11% to 22% of the original level.
On the bass test the two waves point opposite ways. The extra power from 100 to 3,000 Hz fell from 7.2% to 0.4%.
The dip deepened from 0.5 to 6.4 dB, or 8.1 dB with 50 ms. No volume curve can keep two opposite waves from cancelling as they cross.

As a check, no jump and two identical bars both scored 0.00. On that same bass note a hard cut scored 14.75,
a 2 ms blend 13.50, the drawing 6.70 and the winner 4.78.
On the bench's low notes the peaks above 3 kHz were −8.9, −76.4, −94.6 and −128.8 dB respectively.
Even at 5 ms, the shortest blend under [rule 31](../SPEC.md#exact-rules-loops), our curve gave −100.2 dB.
On the three recordings our worst peak increase above 3 kHz was 0.00 dB against the louder straight excerpt.

## The first kick

We put a kick in the new lap and silence in the old one.
The [bench](../bench/src/measure/kicks.rs) fits the first 20 ms of the kick, then subtracts the fitted kick to measure what changed.
With all three finalists, the kick on the beat landed within 0.001 ms, at 0.00 dB change, with −151.9 dB left.
Centring the 40 ms blend on the beat lost 1.30 dB. Starting there lost the attack. Both fail the kick test.

A kick 20 ms ahead of the line still lost 1.29 dB with the winner and 0.76 dB with 50 ms. The grid matters.
And when Loop out takes effect too late to finish the blend before the kick, the first return can miss it.
For example, with just 10 ms left, the new volume at the beat is only 10% under rule 31 with the 40 ms blend.
If the beat has already passed, nothing can put its attack back. Listen to the first jump separately.

## How we scored

The ear groups nearby frequencies in [critical bands](https://cdn.head-acoustics.com/fileadmin/data/global/Application-Notes/SVP/Acoustics-Glossary_e.pdf#page=11).
Music can hide a quieter sound nearby in pitch and time, especially just after it. This is [masking](https://www.mdpi.com/2076-3417/9/14/2854).
A falling level can mark the [end of a note](https://aubio.org/phd/thesis/brossier06thesis.pdf#page=175).
The following numbers and weights are our guesses. The score has no listening-test calibration.

Every 5 ms we measure 46 ms of sound, giving most weight to the middle.
We compare with both places played straight. A drum hit in either original can explain an edge.
We add the largest reading of each of four kinds across the join.

- **New sound.** In each band take the extra amplitude above the louder original and square it.
  Divide by the estimated masking power. Add one, convert to dB and count one point per 10 dB.
  We use 1% of the louder band's power, plus a floor of −90 dB.
  Before taking 1% we add 10% of the band below, 1% of the band above, 20% from 10 ms earlier and 5% from 5 ms later.
- **Dip or bump.** One point per 3 dB outside the two original levels. We use short-term power as a rough guide to loudness.
- **Thump.** Take any extra power from 100 to 3,000 Hz above the louder original in that range.
  Divide by the louder original's total power. Ten times the square root gives points. This can count voices too.
- **Cut note.** In any band, how much faster does the amplitude fall in 10 ms than in either original?
  One point for every extra quarter of the original full-band level lost. This cannot identify individual instruments.

For each group we count the worst score twice and the mean once, then divide by three. First and laps count equally.

## Try it

From `engine`, run `cargo run -p deck-bench --example loop_lab -- OUTPUT`.
The [lab](../bench/examples/loop_lab.rs) prints every result and writes 70 WAVs of the seven generated pieces.
Names are `piece-{lap,late}-{winner,second,drawing,hard,straight}.wav`.
Each plays six beats. Only the first jump in `late` starts 60 ms late. The kick alone repeats exactly as a control.
We match average [K-weighted](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-4-201510-S%21%21PDF-E.pdf) power in overlapping 400 ms windows.
FFmpeg's `ebur128` meter read −23.7 LUFS on all 70 files.

To include the recordings in the measurements, add a second folder argument.
Use `ffmpeg -i INPUT -ac 1 -ar 44100 -f f32le GENRE.f32` for
[funk](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1100839),
[electronica](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1100844) and
[edm](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1500026).
