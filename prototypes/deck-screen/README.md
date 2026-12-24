# The screen of the player: four prototypes

An exploration ahead of chapter 4. Nothing here is decided.

Open `strip-3/index.html` through a web server: that is the newest one. `index.html` explains the three older directions and opens each one. From this folder, `python3 -m http.server 8000 --bind 127.0.0.1` is enough. There is nothing to build.

| Folder | Direction |
|---|---|
| `strip-3/` | Third round. The layout of the screen that the owner likes, with fewer keys. A loop is one zone that stays in its place |
| `strip/` | Second round. Laid out and worked like a CDJ-3000, but the waveform stays while you browse. The first round is in the git history |
| `hold/` | The list is there only while a button is held. No touch |
| `column/` | An upright waveform that keeps its place, and a finger for the rest |
| `core/` | What they share. [README](core/README.md) |
| `look.css` | Every colour, size of type and gap |

What others do, the panels and their sources: [research.md](research.md).

## The third round of Strip

![A loop of 4 beats: one amber zone, and to the right of it the track that comes after the loop](pictures/strip3-loop.webp)

- **The picture is always one stretch of the track.** The white line stands still and the track moves under it. At the end of a loop, the sound goes back to beat 1 and the picture goes back with it. To the right of the loop you see what comes after it.
- **One place for each thing.** Three tabs on top: Waveform, Browse, Search. On the left, three switches. On the right, the loop, the jumps and what the knob does now.
- **One knob for loops.** Push it to start a loop or to leave it. Turn it to make the loop half or double as long. This takes the place of Exit, 4 beat, 8 beat and the row of sizes.
- **The other knob** zooms on the waveform and moves through a list. Hold it on the waveform to move the red lines. Only a push keeps them.
- **The beats of the other player** hang on top of the waveform, at the same scale. When two tracks are in time, two marks make one straight stroke.
- **The waveform is grey.** So red only means a first beat, amber only a loop, and green only playing.

How many things there are to press, counted by `strip-3/test/count.py`:

| | Second round | Third round |
|---|---|---|
| On the box, with the wheel, the knobs and the tempo slider | 22 | 8 |
| On the screen, with the waveform open | 3, or 11 and 12 with the loop sizes and the jumps open | 8 |
| On the screen, with a list open | 11 | 10 |
| On the screen, with the search open | 40 | 41 |

What went away: Tag list, Playlist and Back (there is one tab for lists), Exit, 4 beat and 8 beat (the loop knob), the rows with loop sizes and jump sizes, and the choice between time gone and time left. Slip, Quantize and Key lock moved from the box to the screen.

### Tests of the third round

They are in `strip-3/test/` and drive the real page with the real engine. `bun test strip-3` checks the drawing without a browser. The others need Python and Playwright, for example `uv run --with playwright python strip-3/test/loops.py OUT size`.

| Script | Question |
|---|---|
| `loops.py` | Is there one zone, in the right place, in each picture? It reads the pixels of each picture |
| `faults.py` | Do the faults that two testers found stay away? |
| `same.py` | Do the older pages still look and work the same? |
| `count.py`, `pictures.py` | The count above, and the five pictures |

## What is real

The sound engine is the one of this repo, steps 1 to 5, compiled to WebAssembly (`core/engine/build.sh`). The music, the 5,000 tracks and their waveforms are calculated.

## What we learned

Three AI testers who hadn't built the screens did the same tasks on the first three. A fourth did them on the third round of Strip. An action is one press, one tap, one turn or one hold.

| Task | Strip, first round | Hold | Column | Strip, third round |
|---|---|---|---|---|
| Find a known track and go back | 9 to 11 | 4 to 30 | 5 to 7 | 9 |
| Load a known track while another plays | 10 to 13 | 5 to 31 | 7 | 8 |
| Loop of 4 beats, then 2, 1, 2, leave | 6 | 6 | 6 | 5 |
| Repair a wrong first beat | 2 | 1 | 3 | 2 |

The second round of Strip has only been counted by a script that takes the shortest way: 8 actions to find a known track and go back, 9 to load one, 5 for the loop, 2 to repair a first beat.

What the owner said after trying the first round: the loop must be shown as on a CDJ, the knob must zoom when the waveform is on the screen, and the player needs the row of buttons that a CDJ has on top.

What the owner said after trying the second round: a loop must never be drawn again and again to the right. The line goes back to beat 1, so that you see what comes after the loop. And there were too many buttons.

- A knob that does something at once when you hold it changes things by accident. Now a hold only shows the new place of the red lines, and a push keeps it.
- A contact of a cheap knob can bounce: one push arrives as two. Then a loop starts and stops at once. The second push within a short time doesn't count.
- One colour needs one meaning. Green was "playing" and also "this key fits", and the tester asked what it meant. Now a key that fits stands in a frame.
- Lines must not look certain before the check is done. Two of the three testers saw wrong red lines look right just after a load.
- A list must compare BPM and key with what the other player plays. So the two players must be connected to each other.
- "New" is only useful with "goes with the music of now". The tracks that go with it stand on top.
- A keyboard that disappears by itself makes people tap the wrong thing.
- Undo must go back one step, never past a good repair.
- A short press where a long one is needed must say so, and do nothing else.
- Large letters that appear during a fast turn must not cover the chosen row.

## Measured

- The loop of the third round, in 18 states and 8,344 pictures, with up to 15 laps in one state: never more than one zone. Its edges were at most 22 ms of music from the right place, and one pixel is 13 ms. The track to the right of the loop looked the same as without a loop: the mean difference in brightness was 0.0 of 255. If the next lap stood there, it would be 32 to 116. The same test on the drawing of the first round fails, as it must: there the next laps stand on the right.
- Hearing where a track changes, to check the first beat: on 160 calculated tracks, 158 right, 2 without an answer, 0 wrong. No real music was tried.
- Smoothness of the first Strip, in a browser without a window, on the development computer: in 1,200 pictures the waveform never went backwards, and it was within 0.01 ms of its right place. One picture took 33 ms instead of 17. In a later run of 400 pictures, one took 50 ms and the place was up to 0.17 ms off. This says nothing about a Raspberry Pi 5.

## Not tried

A Raspberry Pi, a real wheel or knob, a finger on a real panel, a dark room, real music.
