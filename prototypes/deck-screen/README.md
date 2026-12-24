# The screen of the player: three prototypes

An exploration ahead of chapter 4. Nothing here is decided.

Open `index.html` through a web server: it explains the three directions and opens each one. From this folder, `python3 -m http.server 8000 --bind 127.0.0.1` is enough. There is nothing to build.

| Folder | Direction |
|---|---|
| `strip/` | Second round. Laid out and worked like a CDJ-3000, but the waveform stays while you browse. The first round is in the git history |
| `hold/` | The list is there only while a button is held. No touch |
| `column/` | An upright waveform that keeps its place, and a finger for the rest |
| `core/` | What they share. [README](core/README.md) |
| `look.css` | Every colour, size of type and gap |

What others do, the panels and their sources: [research.md](research.md).

## What is real

The sound engine is the one of this repo, steps 1 to 5, compiled to WebAssembly (`core/engine/build.sh`). The music, the 5,000 tracks and their waveforms are calculated.

## What we learned

Three AI testers who hadn't built the screens did the same tasks. An action is one press, one tap, one turn or one hold.

| Task | Strip, first round | Hold | Column |
|---|---|---|---|
| Find a known track and go back | 9 to 11 | 4 to 30 | 5 to 7 |
| Load a known track while another plays | 10 to 13 | 5 to 31 | 7 |
| Loop of 4 beats, then 2, 1, 2, leave | 6 | 6 | 6 |
| Repair a wrong first beat | 2 | 1 | 3 |

The second round of Strip has only been counted by a script that takes the shortest way: 8 actions to find a known track and go back, 9 to load one, 5 for the loop, 2 to repair a first beat.

What the owner said after trying the first round: the loop must be shown as on a CDJ, the knob must zoom when the waveform is on the screen, and the player needs the row of buttons that a CDJ has on top.

- Lines must not look certain before the check is done. Two of the three testers saw wrong red lines look right just after a load.
- A list must compare BPM and key with what the other player plays. So the two players must be connected to each other.
- "New" is only useful with "goes with the music of now". The tracks that go with it stand on top.
- A keyboard that disappears by itself makes people tap the wrong thing.
- Undo must go back one step, never past a good repair.
- A short press where a long one is needed must say so, and do nothing else.
- Large letters that appear during a fast turn must not cover the chosen row.

## Measured

- Hearing where a track changes, to check the first beat: on 160 calculated tracks, 158 right, 2 without an answer, 0 wrong. No real music was tried.
- Smoothness of the first Strip, in a browser without a window, on the development computer: in 1,200 pictures the waveform never went backwards, and it was within 0.01 ms of its right place. One picture took 33 ms instead of 17. In a later run of 400 pictures, one took 50 ms and the place was up to 0.17 ms off. This says nothing about a Raspberry Pi 5.

## Not tried

A Raspberry Pi, a real wheel or knob, a finger on a real panel, a dark room, real music.
