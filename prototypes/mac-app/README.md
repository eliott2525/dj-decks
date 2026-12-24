# The Mac app: three designs

An exploration ahead of chapter 3. Nothing here is decided, and this isn't an app: it is three ways to try how you would work.

Open `index.html` through a web server. It compares the three and opens each one. From this folder, `python3 -m http.server 8000 --bind 127.0.0.1` is enough. There is nothing to build.

| Folder | How you repair a wrong first beat |
|---|---|
| `line/` | By eye, many tracks at once. All rows of the list lie on one red line, and you pull a row until it fits |
| `ask/` | By one answer. The app shows the same place as four loops, and you press 1 to 4 |
| `tap/` | By ear, one track at a time. You tap on the first beat while the track plays |
| `core/` | What they share: the invented tracks, the beat lines, the stick, undo. [README](core/README.md) |

What other programs do, with sources: [research.md](research.md).

## What is real

The beat lines and their repairs, with undo. Your own track, when you give one: it is read and played in the browser with a simple beat finder. The 2,000 tracks, their waveforms, the folder, the analysis and the stick are invented, and invented tracks have no sound. 14 of them say that they aren't sure, and 13 are wrong without saying so. That number is a guess, a little more than the 1 wrong first beat in 200 tracks of [our beat finder](../../engine/notes/06-beat-finder.md#the-size-of-the-model). How often it knows that it isn't sure, nobody has measured.

## What we counted

AI testers who hadn't built the designs did the tasks, and scripts repeated them with real mouse and key steps in one browser (Chromium, without a window). An action is one press, click or pull.

| Task | Line | Ask | Tap |
|---|---|---|---|
| One wrong first beat | 1 | 1 | 1 or 2 |
| Wrong only after the break | 1 pull | 2 | 3 |
| All 14 tracks that aren't sure | 14 with the mouse and 2 turns of the wheel, 31 with the keys | 16 | 29, added up from separate runs |
| A wrong track that the app is sure of, by its name | 4 | 3 | 3 |

All 14 were right at the end in each design. Tap also costs waiting: the music must reach the first beat.

## What we learned

- **Show the wrong ones among the right ones.** A row that doesn't fit is easy to see between rows that do. Only Line shows this at the size of a whole list.
- **In a list, letters search. Letters are keys only while you repair.** All three designs broke this at first. In one, typing a name halved the tempo of a good track.
- **A long press must not answer many tracks.** One held Return marked all 14 as right.
- **Dimming can lie.** When the part before the red line was dark, all four answers of Ask seemed to start at the line.
- **A strong stop on the kick.** A fast turn of the wheel went past it, and the wrong place was accepted without a word.
- **A stick that was stopped halfway isn't ready.** The app must remember which tracks are on it, with which answers, and which playlists you chose.
- **What you chose and what plays must be the same track.** Otherwise a key changes the wrong one.

## Not tried

Real music with a person listening, a real Mac, Safari, a trackpad, the time that a repair takes, tapping by ear, and the owner. Every invented track has a clear change of sound. Real tracks don't always, and that makes Line and Ask look better than they may be.

## Test

```sh
bun test prototypes/mac-app/core
```
