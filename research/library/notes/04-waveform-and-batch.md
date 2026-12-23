# The waveform and the night of analysis

The rules are in [SPEC.md](../SPEC.md) (6 to 25a), and the code is in [`wave`](../wave) and [`prepare`](../prepare). What to take in chapter 3:

- **The waveform:** 150 columns a second, one byte each for the peak and for low, mid and high. No packing.
- **Who a song is:** a hash of the packed sound, without the tags.
- **Answers and corrections:** two separate lists in one SQLite file on the Mac. Nothing can change a line in the list of corrections, not even our own code by mistake.

How sure we are:

- **The two lists: very sure.** We stopped the program 1,379 times without warning. No answer and no correction was lost or changed. A lock, as in DJ programs, can be forgotten. Here nothing has to be locked.
- **The hash: sure for MP3, M4A, FLAC, WAV and AIFF.** Six usual programs wrote new tags. The id stayed the same whenever the sound did, and changed whenever the sound moved. We only used made-up tracks. Files from shops can hold surprises.
- **The waveform: sure of the format, less of the look.** We looked at one picture of a whole track, of 4 seconds and of half a second. The owner should see it with real music on the real screen.

## The waveform

A track of 6 minutes takes 216 KB. A kick that is alone begins in the right column or the next one, in `peak` and in `low`. This also holds at 44.1, 48 and 96 kHz. In whole made-up house tracks, with bass and other drums around it, `low` begins this many columns after the known beat (7,098 kicks in 48 tracks, house only):

| 2 before | 1 before to 1 after | 2 after | 3 to 5 after |
|---|---|---|---|
| 1 % | 76 % | 14 % | 9 % |

The filter isn't the cause, because a kick that is alone is right. Our made-up kicks start as high as 400 Hz and fall below 200 Hz only after up to 40 ms (calculated), and a bass note can hide the start. We ran six of the tracks again without bass and pads: nothing came early any more, and nothing more than 3 columns late. So the beat line should be compared with `peak`.

One column lasts 6.7 ms. The three bands are filtered forwards and then backwards, so the filters add no delay. A filter that only runs forwards would.

| Other way | Size for 6 minutes | Why not |
|---|---|---|
| 75 columns a second | 108 KB (calculated) | One column is 13 ms. At 130 BPM that is 3 % of a beat, and it shows when you zoom in |
| 300 columns a second | 432 KB (calculated) | Finer than a screen shows: 4 seconds would be 1,200 columns |
| Highest and lowest number instead of one peak | 270 KB (calculated) | In loud tracks the two sides differ by more than 10 % in 45 to 89 % of the columns, so it would show a little more. Easy to add later, as format 2 |
| Packed with gzip, or with a code made for small numbers (Rice) | Loud tracks: 43 to 97 %, and 39 to 83 % | It usually saves less than half, and costs code in the player |

## Who a song is

| Changed by | The id | The sound |
|---|---|---|
| Title, artist or picture written by `ffmpeg`, Mutagen, eyeD3, TagLib (`kid3`), `metaflac` or AtomicParsley | the same | the same first frame |
| The same with `ffmpeg`, on an MP3 without a LAME header | **another one** | **starts 529 frames earlier** (12 ms). `ffmpeg` adds a header |
| TagLib on a plain `.aac` file | **another one** in 7 of 40 files | **damaged**, see below |
| Another encoder or another kind of file | another one | see below |

- **The second line is why the start is in the hash.** The music is the same, but a grid would be 12 ms off. The hash covers the silence that the decoder leaves out, so the song counts as another one and `look_alikes` offers the old corrections.
- **TagLib 1.13.1 can damage plain `.aac` files.** When the three letters `ID3` happen to be somewhere in the sound, it writes the new tag there, in the middle of the music. In one of our files, everything behind it was lost. So the new id is right. Don't change the tags of such files.
- **A hash of the whole file** changes with each new title. The song would lose its corrections each time.
- **The path** changes when a folder is renamed. Another track under the old name would even get the wrong grid.
- **WAV:** Symphonia 0.6.1 reads one kind of title in a WAV and forgets it, and never sees the other kind. We read both ourselves.

### Two files of the same music

We made each kind of file from the same WAV, for 16 tracks (13 for MP3 and AAC, which end at 48 kHz), and compared the sound frame by frame. The beat finder then ran on both:

| Kind | Sound starts later by | Grid moves by |
|---|---|---|
| FLAC, ALAC, AIFF, 24-bit WAV | 0 | 0 ms |
| MP3 with a LAME header, constant or variable | 0 | at most 0.1 ms |
| AAC in M4A | 0 | at most 0.1 ms |
| MP3 from the encoder Shine | 528 frames | 11 to 12 ms |
| MP3 without a LAME header | 1,105 frames | 23 to 25 ms |
| Plain AAC (`.aac`) | 1,024 frames | 21 to 23 ms |

So the corrections of an MP3 can usually go to its WAV, but a program can't know that alone. That is rule 25. `ffmpeg` and our decoder started at the same frame in every file. We didn't compare with a Mac's own decoder or with other DJ programs. [Note 01](01-existing-software.md) has cases where those differ.

## A night of analysis

One run of about a minute, on a shared home server (Intel Core i5-10505, load 0.4, 2026-12-23), release build, with the finished key finder. Four made-up tracks of 6 minutes: MP3, M4A, FLAC and WAV. For each track, unpacking (decoding) takes 0.34 s, the beats 0.16 s, the key 0.64 s and the waveform 0.29 s.

| Threads | One track | Most memory | 500 tracks, calculated | 5,000 tracks, calculated |
|---|---|---|---|---|
| 1 | 1.51 s | 150 MB | 13 min | 2 h 6 min |
| 2 | 0.74 s | 323 MB | 6 min | 1 h 2 min |
| 4 | 0.43 s | 534 MB | 4 min | 36 min |

- **Space:** 231 KB for each track, so 1.2 GB for 5,000 (calculated). Nearly all of it is the waveform.
- **Saving:** about 16 ms for a small answer, 23 ms for a correction and 29 ms for a waveform. Each one waits until the disk really has it.
- **With the AI model for the beats:** it takes [17.5 s for each track](../../../engine/notes/06-beat-finder.md) on GitHub's Mac M1. Calculated: 2.4 hours for 500 tracks and 24 hours for 5,000. That is three nights of 8 hours, and it works because a night can be stopped anywhere.

What the tests show, each on real files:

- **Stopped without warning:** 1,379 kills at random moments, in 475 batches of 72 answers. 1,140 of them came after new answers had been saved. The next run made only what was missing. A batch made 7 answers twice in the middle case, and at most 38.
- **A better analyser:** it makes its own answers again and no others. A corrected grid, a corrected key, "no steady beat" and a correction that was taken back all stayed the same, to the last bit. The same holds after a new name, another folder, new tags, a file that was gone, and two copies.
- **Broken files:** an empty one, one that is cut, a text called `.mp3`, and an analyser that panics. Each is written down with its reason, and the others go on.
- **Stop:** an analyser can't be interrupted. When one needs 2 seconds, stopping takes those 2 seconds.

| Other way to keep corrections | Why not |
|---|---|
| One grid with a lock (rekordbox, Serato, Traktor) | A forgotten lock loses the work. The found grid is gone, so "take it back" isn't possible |
| A text file next to each track, as in our test window | It stays behind when the track moves. It also writes into the folders of the music, and 5,000 small files can't be saved in one step |

SQLite is version 3.55.0, inside our program. We use its older and simpler journal, not WAL, with `synchronous = EXTRA` and `fullfsync = ON`. So the library is one file. The fault in WAL from [note 01](01-existing-software.md) can't touch it.

## What fails or is open

- **An APE tag with a picture at the end of an MP3 is played as sound.** `deck_decode` took such a picture for sound and added 64,512 frames in our test. The start doesn't move. The engine should cut these tags first, as `identify` does.
- **`identify` uses two files of the engine directly**, so that both leave out the same silence. In chapter 3, `deck_decode` should offer this itself.
- **A correction from a stick doesn't say which decoder it belongs to.** We write down our own number. If a player has an older decoder, that is wrong. The number should travel with the correction.
- **A track that kills the whole program**, for example with too little memory, is tried again each night and blocks the rest. We haven't seen one.
- **A cut or damaged song gets its answers without a word.** `deck_decode` says when a file ends too early or has damaged pieces, and `prepare` forgets it. If the disk fails for a moment in the middle of a song, answers for a part of it can stay for good. Chapter 3 should keep what the decoder says next to the answers, and show it.
- **Each scan reads every file completely.** That is safe, and slow for a large library on a slow disk.
- **Not tried:** a Mac, a real library, a power cut on a real disk.

## Do it again

In `research/library`. `formats` needs `ffmpeg` and uses the other programs if they are there. Delete the folders afterwards.

```sh
cargo test -p library-wave -p library-prepare
KILLS=100 cargo test --release -p library-prepare --test kill -- --nocapture
cargo run --release -p library-prepare --example batch -- FOLDER 4 6 1,2,4   # tracks, minutes, threads
cargo run --release -p library-prepare --example formats -- FOLDER 4 0       # tracks, first track
cargo run --release -p library-prepare --example shapes -- FOLDER 12 0       # it also draws wave.svg
```
