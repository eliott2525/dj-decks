# A test set of real sound with known beats

These scripts fetch public music and drum recordings, check their labels against the sound, and write tracks that the exam of the beat finder can judge. The sound and the labels stay outside git. Only scripts, addresses and checksums are here.

Whoever changes the finder looks at the `tuning` folders only. The `held` folders are for counting at the end.

## The sets

| Set | Tuning | Held out | Steady tempo | Beats known | First beats known | Kicks known | Exact |
|---|---|---|---|---|---|---|---|
| `groove` | 11 (14 min) | 12 (15 min) | 23 | 23 | 23 | 0 | 12 to 34, middle 23 |
| `slakh` | 6 (8 min) | 9 (11 min) | 15 | 15 | 12 | 0 | 1 to 21, middle 7 |
| `mshoxx` | 6 (10 min) | 10 (14 min) | 11, and 5 that change | 16 | 10 | 0 | 1 to 11, middle 4 |
| `rwc` | 12 (15 min) | 14 (18 min) | 26 | 26 | 26 | 0 | 3 to 5, middle 3 |
| `candombe` | 3 (4 min) | 5 (6 min) | none | 8 | 8 | 0 | 2 to 15, middle 4 |
| `machines` | 12 (16 min) | 14 (18 min) | 26 | 26 | 26 | 26 | 0 |
| `loops` | 15 (18 min) | 15 (18 min) | 30 | 30 | 30 | 0 | 1 to 11, middle 2 |
| `giantsteps` | 50 (50 min) | 50 (50 min) | 100, only roughly | 0 | 0 | 0 | |
| **All** | **115 (133 min)** | **129 (151 min)** | | | | | |

- **Exact** is the line `exact` of the truth file, from the smallest to the largest: how far the beats can be from the sound, in ms, by our own measurement.
- **Kicks** are only known for the drum machines. Everywhere else the exam judges the beats, not the start of the kicks.

| Set | What it is | Licence | Link |
|---|---|---|---|
| `groove` | Drummers on an electronic kit, who play to a click. Many styles | CC BY 4.0 | [Groove MIDI Dataset](https://magenta.tensorflow.org/datasets/groove) |
| `slakh` | Full songs, made from MIDI files with sampled instruments. The source has only 16 kHz | CC BY 4.0 | [BabySlakh](https://zenodo.org/records/4603870) |
| `mshoxx` | Electronic music, produced in Reason: game, house, chillout, 8-bit. Mono | CC BY-NC-SA 4.0 | [mshoxxDB](https://zenodo.org/records/19599752) |
| `rwc` | Studio recordings: dance music and Japanese pop, with singers | CC BY-NC 4.0, sound and labels | [Sound](https://zenodo.org/records/18656623), [labels](https://github.com/rwc-music/rwc-annotations) |
| `candombe` | Three to five drummers from Uruguay, without a click | CC BY 4.0 | [Candombe](https://zenodo.org/records/6533068) |
| `machines` | Techno and trap from drum machines and samples. We put 4-bar and 8-bar loops one after the other | CC BY 4.0 | WaivOps [EDM-TECH](https://zenodo.org/records/17584890), [HH-TRP](https://zenodo.org/records/15734094) |
| `loops` | Loops of many producers. We put drums, bass and a melody together, with a start and a break where parts are missing | Each loop CC0 or CC BY 3.0. `sources.tsv` names each author | [Freesound Loop Dataset](https://zenodo.org/records/3967852) |
| `giantsteps` | One minute from the middle of 2-minute shop previews of electronic music | **No open licence is named, for the labels or the sound.** The authors published the set for research, and their own script fetches the previews from their university | [GiantSteps tempo](https://github.com/GiantSteps/giantsteps-tempo-dataset) |

NC means that nobody may earn money with it. We use these files only for testing, and never pass them on.

## Real music for the first beat only

The sound of GTZAN is not public, but [pictures of it are](https://zenodo.org/records/13922116), in the form that the AI model reads (CC BY 4.0). [`first_beats.py`](first_beats.py) lets the model listen to these pictures of real music. The sound file next to them is made up: one kick on each beat that people marked. So the finder gets an easy grid, and the exam tests only the count.

Of 999 pieces of 30 seconds, 472 have a steady tempo and four beats in each bar. Pieces with an even number are for tuning, the others are held out. People tap a few hundredths of a second beside a beat, so this set says nothing about kicks.

## The model already knows some of these sets

The AI model, Beat This!, was trained on recordings of `groove`, `rwc` and `candombe`. Its answers there can be better than on new music. [Its authors warn about this](https://github.com/CPJKU/beat_this). It was not trained on GTZAN. The finder without the model has no such problem, because nothing in it was trained.

## How it is split

| Set | The same … is never on both sides |
|---|---|
| `groove` | drummer |
| `slakh`, `mshoxx`, `rwc` | song |
| `candombe` | group of players |
| `machines` | tempo, and so no loop |
| `loops` | author |
| `giantsteps` | block of 1000 numbers in the shop, because neighbours can be one release |

Some things are on both sides all the same. All of `mshoxx` is by one producer. `machines` can use the same kick sample on both sides, because nobody wrote down which samples a loop has. In `rwc`, a singer or a composer can have songs on both sides. In `candombe`, one player may be in two groups. In `giantsteps`, we don't know the artists.

## How we checked the truth

[`measure.py`](measure.py) measures where the sound gets louder, in three bands, to 1 ms. It knows nothing about the finder. For each track it asks: does something begin on the beats, how far away, and does that change on the way? On the 26 tracks of `machines`, where we know the kicks, the middle distance is at most 1 ms.

| Set | Taken out | Why | Repaired |
|---|---|---|---|
| `groove` | 15 | 9 recordings are more than 35 ms from the click in a part of the track. 6 move by more than 10 ms | |
| `slakh` | 5 of 20 | In 3, the notes ignore the beats of their own MIDI file. In 2, the tempo changes | 3 songs lost their first beats, because the notes don't confirm them |
| `mshoxx` | 2 of 18 | One changes to 6/8, one is up to 39 ms off | 2 MIDI files count twice as fast as the author. 6 songs lost their first beats |
| `rwc` | 25 | 23 have labels that don't follow one tempo, 1 moves, and in 1 the hits are spread too far | **All 26.** The labels lie up to 22 ms after the sound, most of them 14 to 21 ms. We took the count and the first beats from the label, and the place from the sound. Many tempos then came out as whole numbers, to 0.003 BPM |
| `candombe` | 2 of 10 | Too steady to say that there is no steady tempo | |
| `machines` | 64 loops, 1 tempo | Too many kicks more than 2 ms from their beats | Each kick is up to a few ms early or late. We found each one by comparing it with the first kick, and put the middle one on the beat. A kick more than 2 ms away is not in the truth |
| `loops` | 107 loops | 73 are not whole bars long at their labelled tempo. 18 don't begin with a sound. 8 have no low hit at the start. In 8, the hits are off the beats | |
| `giantsteps` | 166 of 664 | In 165, the two public labels differ by more than 1%. In 1, we don't hear the tempo | |

A track was also taken out when a part of it was too far from its beats, when the beats moved by more than 10 ms on the way, or when something begins on too few beats. The lists with a reason for each are in `WORK/notes/SET.out.tsv`.

## What it can and can't prove

- **`machines` is the only set that shows whether a grid lies on the kick.** But the tracks have only drums, a few synths and one loop at a time.
- **`rwc`, `mshoxx` and `loops`** show whether the grid is on the beat, to a few ms, with bass, chords and melodies.
- **`groove` is loose.** The truth is the click, and good drummers play 10 to 30 ms before it. A grid that is 30 ms off can still count as right. It does show half a beat off, a wrong tempo and a wrong first beat.
- **`candombe` and the pieces of `mshoxx` that change their tempo** have no steady grid. There, only a doubt or no answer is right.
- **`giantsteps` only shows the tempo, within 3%.** Its labels are whole numbers, and many are 1 BPM off by our measurement. The project had used 100 pieces of this set before, and [the note about it](../../notes/06-beat-finder.md) doesn't say which ones. So some of the held-out ones may not be new.
- **The first beats** come from the people or programs who made the files. We checked them against the notes in `slakh` and `mshoxx`, and by a low hit at the start of each drum loop in `loops`. In the trap tracks of `machines`, almost no kick is on the third beat, where trap has its snare, so the count fits. In the techno tracks the kicks are on all four beats, and prove nothing. A loop that starts on the third beat would still pass. In `groove`, `rwc` and `candombe` we took them as they are.
- **Loops of different authors don't fit musically.** The keys don't match.
- **There is no real drum and bass with known beats.** We found no such set with sound that may be used. `giantsteps` has some, with a tempo only.

## Sets that we left out

- **Slakh2100**, the large version at 44.1 kHz: one archive of 104 GB with the files in random order, so there is no way to take a few songs.
- **Salsa**: only short pieces of the songs are public.
- **The other data of Beat This!**: only pictures of the sound are public, and the model was trained on them.
- **STAR Drums**: 181 GB.

## Running it

It needs Python 3.12 or later with `numpy`, `scipy`, `soundfile`, `mido` and `pyyaml`. WORK is a folder outside git.

```sh
python3 -m venv WORK/venv && WORK/venv/bin/pip install numpy scipy soundfile mido pyyaml
WORK/venv/bin/python -I make.py WORK              # all sets
WORK/venv/bin/python -I make.py WORK rwc loops    # only these
cd engine
cargo build --release -p bar-finder --example exam
target/release/examples/exam files WORK/rwc-tuning --threads 4
```

For GTZAN, it also needs `onnxruntime` and the model that the bar finder uses:

```sh
WORK/venv/bin/python -I first_beats.py WORK beat_this.onnx
target/release/examples/exam files WORK/gtzan-tuning --model beat_this.onnx --keep WORK/gtzan-tuning-heard
```

It downloads about 6.3 GB and needs 8 GB on the disk. The first time takes about half an hour, because Zenodo allows only a limited number of requests in a minute. After that, one set takes a few seconds to a minute and a half. `-I` keeps Python from loading code out of the folder with the downloads.

| File | Job |
|---|---|
| [`make.py`](make.py) | The command |
| [`sets.py`](sets.py) | `groove`, `slakh`, `mshoxx`, `rwc`, `candombe` |
| [`loops.py`](loops.py) | `machines`, `loops`, `giantsteps` |
| [`first_beats.py`](first_beats.py) | GTZAN, for the first beat only |
| [`measure.py`](measure.py) | Our own measurements |
| [`fetch.py`](fetch.py) | Downloads single files, also out of a big archive, and checks their sums |
| [`output.py`](output.py) | Writes the tracks, the truth files and the notes |
| `sources.tsv` | Address, SHA-256 and author of each downloaded file. A file with another sum stops the script |
