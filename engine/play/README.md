# deck-play: play a track on Linux, without a window

It loads a track, plays it with a script or with the keyboard, and reports how long each block took, what came late, and what the computer was doing. We use it to compare two versions of the engine on the same machine, first here and later on the Raspberry Pi 5.

It uses the same engine, key lock, decoder and [`live`](../live) as the Mac window, so it measures what one hears. It only looks for beats when you [ask for it](#a-track-that-nobody-prepared).

## Where the sound goes

| `--to` | What it is | What its numbers prove |
|---|---|---|
| `nowhere` | A pretend card with a pretend clock, as fast as the processor can. The default of `run` | How long a block takes, and whether the sound is the same. Nothing about real time |
| `clock` | A pretend card on the real clock: a thread wakes up for each block, as a sound card would ask for it | Whether this computer makes each block in time. Nothing about a sound card or its driver |
| `card` | A real sound card, through ALSA. Only when it was built with `--features card` | The real thing |

Every report says which of the three it was, on its first line and in `"to"`. Only `card` counts for a listening test or for the 30 minutes of the plan.

## Commands

    deck-play run  [options] TRACK     plays a script and reports
    deck-play keys [options] TRACK     plays with the keyboard, and reports at the end
    deck-play run  --stick STICK [options] SONG      plays a song from a stick that the Mac has written
    deck-play keys --stick STICK [options] SONG      the same with the keyboard
    deck-play load [--cold] [--json FILE] [--stick STICK] SONG...    measures how soon songs can play, without playing them
    deck-play find STICK [WORDS]...    lists the songs on such a stick
    deck-play compare BEFORE.json AFTER.json     puts two reports next to each other
    deck-play diff A.wav B.wav         compares two sounds that `--save` wrote
    deck-play scripts                  lists the built-in scripts
    deck-play scripts NAME             prints one, in the language below
    deck-play cards                    lists the sound cards

`TRACK` is a music file on the disk (a pipe is refused), or `made-up` for a track of kicks, notes and noise that the tool calculates itself, always the same. `made-up:SECONDS` sets its length (default 60).

| Option | Meaning | Default |
|---|---|---|
| `--to nowhere\|clock\|card` | Where the sound goes | `nowhere` for `run`. For `keys`: `card` if it was built in, else `clock` |
| `--card NAME` | Which card. Part of the name is enough | The system's own choice |
| `--rate N` | Frames per second of the card, 8000 to 192000 | 48000 |
| `--block N` | Frames per block, 1 to 8192 | 256 |
| `--script NAME\|FILE` | A built-in script or a file. `-` reads it from the input | `everything` |
| `--seconds N` | Play this long. A shorter script starts again from its beginning | Once through the script |
| `--runs N` | Only with `nowhere`: play it all N times, 1 to 100. Each block keeps its fastest time, so other work on the machine counts little | 3 |
| `--stick STICK` | Plays a song from a stick, with the beats that the Mac put there: [see below](#a-stick-from-the-mac) | `TRACK` is a file |
| `--bpm N --first S` | The beats: N per minute, the first one at S seconds | From the library on the stick, from `TRACK.beats.txt`, or 120 and 0 for `made-up` |
| `--beats known\|find` | `find` looks for the beats of a track without any, while it plays: [see below](#a-track-that-nobody-prepared). `find:SECONDS` gives them to the deck at this time at the earliest | `known`: it doesn't look |
| `--busy N` | N more threads that use the processor and the memory as much as they can, 0 to 64 | 0 |
| `--mixer SOCKET` | Only with `--to clock`, on Linux and a Mac: also sends the sound to a mixer that is a program of its own: [see below](#a-mixer-beside-it) | It sends nothing |
| `--priority N` | Asks Linux for a real-time priority for the thread that makes the sound, 1 to 95. The report says what it got. 0 doesn't ask | 0 for `nowhere`, 70 otherwise |
| `--save FILE.wav` | Writes the sound as 32-bit floats | No file |
| `--json FILE` | Writes the report as JSON. `-` writes it to the output, and the text to the error output, so that the two never mix | No file |

`run` and `keys` end with 0 when nothing was late, missing or broken, and with 1 when something was: a late block, a late press, time in which the sound stood still, a frame that wasn't decoded in time, an error of the card, memory reserved while playing, a number in the sound that isn't one, runs that don't sound the same, or a saved file with a hole. They end with 2 when they couldn't run, or couldn't write what you asked for: a wrong option, no such file, no such card, a full disk. A message says why.

- `--runs` above 1 only goes with `--to nowhere`, and `--card` only with `--to card`. `keys` needs a terminal or `--keyboard`, and never goes `nowhere`.
- A card that asks for nothing for 5 seconds, or that needs more than twice the time, ends the run early. That counts as an error of the card.
- A track without beats plays. Loops of beats and beat jumps then do nothing, and a note says so. [`--beats find`](#a-track-that-nobody-prepared) looks for them. `--bpm` alone puts the first beat at the one of the beats file, or at 0. `--first` alone needs a tempo from the beats file.
- A damaged file, or one that stops early, plays as far as it goes, with a note. The end code stays 0.
- `--save` and `--json` never write over the track, its beats, the script, the text of the same run or each other, also when one file has two names. They write to an ordinary file, or `--json` to the output or a pipe that somebody reads.
- When one of the two can't be written, the other one and the text still come, and it ends with 2.
- A block lasts at most a quarter of a second, and a script at least 10 ms.
- Memory is kept in place (locked) only together with a priority. `run` can't be stopped halfway with a report: Ctrl-C just ends it. `keys` always leaves the terminal as it was and gives its report, also when the terminal is closed or something else stops the program.

## A stick from the Mac

[`decks-library`](../../library/README.md) writes a stick with your music and what is known about it. `STICK` is the folder that has `DECKS` in it. `SONG` is the start of the song's number, at least 4 signs, or words from its title, artist or album that no other song has. When several songs fit, it lists them with their numbers.

    deck-play find /media/me/DECKS-1 night
    deck-play keys --stick /media/me/DECKS-1 night drive

- **It takes the beats of the Mac.** The tempo, the first beat and the bar come from the library, exactly as they stand there. Your correction counts before what the Mac found, also one that a player wrote on the stick later. `--bpm` and `--first` count before both.
- **It says which beats it took:** on the screen before it plays, and in the report as `grid`. While you play with the keyboard, the line on the screen counts bars and beats: `bar 12.3` is the third beat of bar 12. When nobody knows where the bars begin, it counts beats.
- **Beats only go with their own music.** All of the file is compared with the checksum in the library. When it is damaged, or another track lies there under its name, it plays without beats, and a note says so. The note also comes when `--bpm` and `--first` say where the beats are. Two WAV files of the same duration have the same length, so the length alone proves nothing.
- **A song that wasn't prepared plays too.** Loops of beats and beat jumps then do nothing. Before it plays, it says whether the Mac hasn't looked yet, found no steady beat, or heard from you that there is none.
- **Doubts stay visible.** It says so when two devices disagree about the beats, also when the answer that counts first is that there are none. `--bpm` alone keeps the first beat of the library, and with it the warnings about that beat.
- **It only reads the stick.** `--save` and `--json` can't write into `DECKS`, also not through a link. With `--stick`, they don't take a file that has several names (hard links) either.
- Without a library, or when all three copies of it are damaged, it ends with 2. You can still play the file itself, with its path as `TRACK`.

### How a song loads

The song can play as soon as its first second is unpacked. The rest is read and unpacked while it plays. The beats come when the last byte was compared, because nobody can know earlier whether it is the right file. They change nothing by themselves ([rule 23a](../SPEC.md)): loops of beats and beat jumps use them from the next press on. A press before that does nothing. When both `--bpm` and `--first` are given, those beats are there from the start.

- **The file is read once.** The decoder and the checksum get the same bytes, from [`deck-load`](../load/src/lib.rs). So the beats can't come to another sound than the one that was compared, also when somebody exchanges the file or the stick in the meantime.
- **The stick is needed until the last byte was read.** After that, the song is in memory. When the stick goes earlier, the song plays as far as it was read, without beats. A note says both.
- **The next song never costs you the one that plays.** That one stays on the deck, and plays on, until the next one can sound. It stays when the next one is damaged, when the stick is gone, also within the first second of the next song, and when the stick never answers. When you choose another song meanwhile, only the newest choice comes, and the stick stops working for the others. Only the first song of a script with more than one round is still read, because it comes back.
- A file above 256 MB, about 25 minutes of WAV, isn't kept whole in memory. It is read as fast as it is unpacked, so its beats come late.
- One song may take a third of the memory of the computer, and all of them together two thirds (rule D12 of the [screen](../../screen/SPEC.md)). So a script with three or more very long songs can be refused.

With `--to nowhere`, loading takes no time: every song is read to its end before the first block, so each run is the same. With `clock` and `card`, it takes the time that it takes. Then the report says when each song was chosen, when it could sound, and when its beats came.

### Is it fast enough?

    deck-play load --cold --stick /media/me/DECKS-1

This loads every song of the stick, one after the other, and puts the times next to the goals of [chapter 5](../../ROADMAP.md): sound within 0.5 s, and everything within 2 s. Name some songs to load only those, or leave `--stick` out for music files. It ends with 1 when a song was slower, was refused, or isn't what the Mac wrote.

`--cold` asks Linux to forget the files first, and the table says how much then really came from the disk. It also ends with 1 when that was too little. Without `--cold`, a second try only measures the memory of the computer. `--json FILE` writes the numbers, without names, and never onto the stick of `--stick` or over a song.

A WAV of 6 minutes has 63.5 MB. In 2 seconds, only a stick with 32 MB per second can give that, whatever the program does. [What we measured](#how-soon-a-song-can-play).

### How soon a song can play

**Only simulated so far.** [A test on GitHub's ARM machines](loading-on-images.sh) puts songs of 6 minutes on sticks that are files: FAT32 and exFAT, with a speed that Linux limits. Nothing of a song is in memory before. Each cell has the time until the first sound can play, and until all of the song is unpacked. It is the middle one of three tries, on the slower one of the two file systems.

| 6 minutes of | MB | 10 MB/s | 20 MB/s | 35 MB/s | 100 MB/s |
|---|---|---|---|---|---|
| WAV | 63.5 | 55 ms, 6.4 s | 20 ms, 3.1 s | 7 ms, 1.8 s | 7 ms, 0.6 s |
| FLAC | 41.5 | 50 ms, 4.2 s | 41 ms, 2.1 s | 7 ms, 1.2 s | 7 ms, 0.4 s |
| ALAC | 41.5 | 7 ms, 4.1 s | 8 ms, 2.0 s | 7 ms, 1.1 s | 7 ms, 0.9 s |
| AAC, 256 kbit/s | 12.2 | 118 ms, 1.2 s | 9 ms, 0.6 s | 9 ms, 0.4 s | 8 ms, 0.4 s |
| MP3, 320 kbit/s | 14.4 | 104 ms, 1.4 s | 90 ms, 0.8 s | 93 ms, 0.6 s | 12 ms, 0.5 s |

- **The first sound came within 0.5 s for each kind of file and each speed.** The slowest single one that we wrote down took 0.28 s, on GitHub's other kind of processor. These numbers are a little too good. The limit lets the first 0.1 s of reading through at once, so on a stick of 10 MB/s, the first sound can come up to 0.1 s later.
- **All of the song came within 2 s when the stick was fast enough for the file.** 35 MB/s is enough for every kind. At 20 MB/s, WAV is too big, and FLAC and ALAC are at the limit. At 10 MB/s, only AAC and MP3 make it.
- **The beats come when the last byte was read,** a moment before all of it is unpacked.

The player before this one waited for the whole file. Until the first sound of a song of a stick:

| | 10 MB/s, before | 10 MB/s, now | 35 MB/s, before | 35 MB/s, now |
|---|---|---|---|---|
| WAV | 6.35 s | 0.01 s | 1.80 s | 0.01 s |
| FLAC | 4.11 s | 0.01 s | 1.08 s | 0.01 s |
| ALAC | 4.10 s | 0.01 s | 1.11 s | 0.01 s |
| AAC | 1.21 s | 0.12 s | 0.31 s | 0.01 s |
| MP3 | 1.40 s | 0.01 s | 0.39 s | 0.01 s |

**The program with the screen has the same loader now.** Its own one read each song twice: once to decode it, and once for the checksum that says whether it is the right file. The same test, also only simulated, with the slowest cell of two file systems and two kinds of processors. Until the first sound:

| | 10 MB/s, before | 10 MB/s, now | 35 MB/s, before | 35 MB/s, now | Chosen while another song is read, 10 MB/s, before | now |
|---|---|---|---|---|---|---|
| WAV | 49 ms | 52 ms | 50 ms | 52 ms | not measured | not measured |
| FLAC | 156 ms | 139 ms | 51 ms | 52 ms | 6.04 s | 0.29 s |
| ALAC | 127 ms | 246 ms | 52 ms | 54 ms | 5.97 s | 0.36 s |
| AAC | 133 ms | 243 ms | 51 ms | 54 ms | 4.06 s | 0.39 s |
| MP3 | 129 ms | 134 ms | 51 ms | 52 ms | 3.68 s | 0.29 s |

- **It asks for half as much:** 64 MB for the WAV and not 127, 44 for FLAC and ALAC and not 87. When there was enough memory, Linux gave the second half without the stick, so all of a song comes as soon as before.
- **A song chosen while another one is read no longer waits for it.** That is where the time went.
- **Slower than before:** ALAC and AAC at 10 MB/s, by about 0.1 s. A song that nobody prepared starts up to 0.1 s later too, and at the latest after 0.2 s.
- **It needs 14 to 64 MB more memory,** because the file stays there until all of it is decoded. The most was 227 MB.

In the same test, one bit of a file was changed: the song played, without beats. A stick was pulled out before the next song: the song before played on. And one was pulled out while a song was loading: what was read played on, without beats. No frame was missing in any of them.

| | First sound | All of it |
|---|---|---|
| Raspberry Pi 5 with a real stick | not measured | not measured |

A real stick also makes pauses of its own, and the processor of the Pi is slower. The command above measures both.

## A track that nobody prepared

With `--beats find`, the player looks for the beats itself. The track plays at once. When the beats are there, loops of beats and beat jumps use them from the next press on.

    deck-play keys --beats find Song.mp3
    deck-play keys --stick /media/me/DECKS-1 --beats find night drive

- **It is our own [beat finder](../notes/06-beat-finder.md), without the AI model.** It gives the tempo and the lines of the beats. It doesn't say where the bars begin, so the line on the screen counts beats: `beat 47`.
- **The sound never waits for it.** The finder works on its own thread, and lets the thread of the sound go first. It starts when the whole track is decoded, because the tempo must be right to the end.
- **New beats change nothing by themselves** ([rule 23a](../SPEC.md)). The music, the cue point and a loop that plays stay as they are.
- **It doesn't guess.** The deck only gets beats that the finder is sure of. Otherwise it stays without beats, and a note says why. A sure answer can still be wrong: [how often](../notes/06-beat-finder.md).
- **What somebody said counts more.** It doesn't look when there are beats already: from `--bpm`, a beats file, the Mac or your correction, also with a doubt about them. On a stick, it only looks when the Mac hasn't looked yet. It doesn't when the Mac found no steady beat, when you said that there is none, when two devices disagree, or when the file isn't the one that the Mac wrote. It also doesn't when a part of the library or a correction on the stick is damaged, because your word about this song could have been in there.
- **It saves nothing.** The beats are gone at the end, and the next run looks again.

With `--to nowhere`, looking takes no time: the deck gets the beats exactly at the time after `find:`, or at the start. So each run is the same, and two reports can be compared. With `clock` and `card`, they come when the finder is ready.

## A mixer beside it

With `--mixer SOCKET`, each block also goes to the program that listens there, such as [`deck-mixer`](../../three/README.md). The mixer can come, go, freeze and come back: the deck never waits for it. What the mixer doesn't take is thrown away. The player looks for it every 50 ms, and needs no mixer to start. What goes over the socket is described in [`wire.rs`](../../mixer/program/src/wire.rs).

## Scripts

One action per line: a time in seconds since the start of the script, then the action. `#` starts a comment, at the beginning of a line or after a space. After `load`, it also needs a space behind it, because the name of a song can have the sign. Lines can be in any order. Two actions at the same time happen in the order of the lines.

| Action | Does |
|---|---|
| `section NAME` | From here on, times are counted under this name. The name can have spaces |
| `load` | Stops the deck and puts the same track on it again: at its beginning, paused, with its cue point there. The tool does it by itself at 0 when the script doesn't |
| `load SONG` | Loads another song: [see above](#how-a-song-loads). `SONG` is the path of a music file, or `made-up:SECONDS`. With `--stick`, it is a number or words, as after the options. The song before plays on until this one can sound, so give it time before the next line |
| `play`, `cue-down`, `cue-up`, `loop-in`, `loop-out`, `loop-exit`, `halve`, `double` | The buttons |
| `quantize on\|off`, `key-lock on\|off`, `slip on\|off` | The switches. The deck starts with quantize and key lock on, like the Mac window |
| `tempo PERCENT` | -16 to 16 |
| `loop BEATS`, `jump BEATS` | An automatic loop and a beat jump, 1/32 to 64 beats. `1/32` works too. A jump can be below 0 |
| `bend PERCENT` | A nudge key, held until `bend 0` |
| `scratch SECONDS WIDTH TIMES` | A hand on the wheel for this long. It moves WIDTH milliseconds of music each way, TIMES a second, and reports every 1 ms |
| `edge SECONDS WIDTH TIMES` | The same with the edge of the wheel, a nudge |
| `end` | The length of the script. Without it, the script ends 1 second after its last action has finished |

Each time the script starts again, the switches and the tempo go back to how the deck starts and the track is loaded again, so every round plays the same. After a scratch, a round can differ from the one before in its last digits, below -140 dB. Nobody can hear that. A hand that is still on the wheel at the end of the script lets go 20 ms before it. The queue of the deck holds 64 actions. When more come at one moment, the others are given with the next block and count as late.

Each round of a script begins with the song of the command line. A script can load 20 other ones.

A mistake in a script ends the tool with 2 and names the line: a word that isn't an action, a number outside its limits, something after `end`, or two hands on the same part of the wheel.

Built in: `everything` (each kind of playback in its own section, then all of them together), `plain` (Play only, for 30 minutes. It needs a track that long, such as `made-up:1800`), `key-lock`, `tiny-loops`, `scratch`, `jumps`.

## Keyboard

Same keys as the [test window](../SPEC.md#the-test-window), without the mouse: Space, C, I, O, Q, K, Up, Down, R, L, H, D, Left, Right, N, M, S, with Shift for the bigger steps. Esc or Ctrl-C ends it.

A terminal often doesn't tell when a key is released. When it can't, C is a short tap, Shift+C holds Cue until the next C, and N and M nudge for 0.2 seconds after the last press or repeat. The first line on the screen says which of the two it is.

With `--stick`, the full stop loads the next song of the list of `find`, and the comma the one before. While a song plays, press the key twice within 3 seconds, or hold it: the first time, it only asks. The new song lands paused at its beginning.

`--keyboard /dev/input/eventN` reads a keyboard that is plugged into this computer, with its releases. Linux gives that to the group `input`. It hears the keys also when another program is in front.

## Report

The text is for people. The JSON has the same numbers, for `compare` and for the tests:

    {
      "tool": "deck-play", "format": 1,
      "to": "nowhere",                     // nowhere, clock or card
      "real_time": false,                  // false for nowhere
      "sound_card": null,                  // its name, only for card
      "card": null,                        // only for card: how it was opened, and its first errors, such as
                                           // {"format": "i16", "channels": 2, "refused": null,
                                           //  "said": [{"at": 12.3, "what": "The requested audio device is not ..."}]}
      "version": "61c5302",                // the commit it was built from, "+changes" when `engine` or `library` had some
      "build": {"rust": "...", "target": "...", "cpu_features": ["sse2"], "profile": "release"},
      "machine": {"cpu": "...", "arch": "x86_64", "cores": 12, "kernel": "...", "governor": "powersave",
                  "allowed_cores": 12},      // fewer when something limits this program
      "rate": 48000, "block": 256, "script": "everything", "script_hash": "...", "runs": 3, "busy": 0,
      "asked_seconds": 108.0,              // null for keys without --seconds
      "seconds": 108.0,                    // how much sound was made in one run
      "track": {"seconds": 60.0, "rate": 44100, "made_up": true,    // never its name. For some files, the length is a
                                                                    // guess until all is decoded, or null
                "mark": "a41f", "beats": "09c2",
                "grid": {"bpm": 124.5, "first": 0.35,      // null when the deck had no beats
                         "bar": true,                      // `first` is the first beat of a bar
                         "from": "owner",                  // your correction, "program" (found by the Mac), "beats_file",
                                                           // "options", "made_up" or "player" (found while it played)
                         "doubts": []}},                   // "beats", "bar", "decoder" (another version made them) or
                                                           // "disagreement" (two devices, and you haven't chosen)
      "stick": {"older": false,            // the newest library was damaged, so this is the one before. null without --stick
                "lost_corrections": 0,     // of a player, and damaged
                "file": "whole",           // or "changed", "unreadable", or "not_finished" when the run was over first, or
                                           // another song took its place
                "disagreement": false,     // two devices said different things about the beats
                "why_no_grid": null,       // or "not_prepared", "none_found", "owner_says_none", "file_changed",
                                           // "file_unreadable", "unusable" (no beat of it is in the track) or
                                           // "not_in_time" (the file was compared when the run was over, or when
                                           // another song was on the deck)
                "library_ms": 0, "check_ms": 0},   // to find the song, and to read the whole file
      "search": {"answer": "sure",         // null without --beats find. Or "unsure", "nothing" (no steady beat), "failed",
                                           // "not_finished", "known" (there were beats) or "left_out" (it may not guess)
                 "not_before": 0,          // the SECONDS of --beats find:SECONDS
                 "took_ms": 0,             // the finder alone, after the whole track was decoded
                 "came_at": 0,             // when the deck got the beats, in seconds. null when it got none, also
                                           // because the run was over first, or another song was on the deck
                 "found": {"bpm": 125.0, "first": 0.3, "sure": 0.98}},   // also when it wasn't sure. null for nothing
      "priority": {"asked": 0, "got": 0, "memory_locked": false},
      "late": {"blocks": 0, "took_too_long": 0, "ready_too_late": 0, "left_out": 0, "once": 0,
               "once_max_us": 0, "stood_still_ms": 0, "presses": 0, "hands": 0, "events": []},
      "missing_frames": 0, "card_errors": {"xruns": 0, "other": 0},
      "time": {"deadline_us": 5333.3, "blocks": 17250, "mean_us": 0, "p50_us": 0, "p99_us": 0, "p999_us": 0,
               "max_us": 0, "max_percent": 0, "max_at": 0.0, "max_in": "key lock"},
      "wake": null,                        // clock and card: how late the thread woke up, {"p50_us", "p99_us", "max_us"}
      "sections": [{"name": "key lock", "blocks": 0, "mean_us": 0, "p50_us": 0, "p99_us": 0, "p999_us": 0,
                    "max_us": 0, "max_percent": 0}],
      "memory": {"track_mb": 0, "deck_mb": 0, "peak_mb": 0, "end_mb": 0, "allocations": 0, "page_faults": 0},
      "cpu": {"sound_percent": 0, "process_percent": 0},
      "decode": {"first_sound_ms": 0,      // null for made-up. After the choice of the song: when it could sound,
                 "read_ms": 0,             // when its last byte was read and compared,
                 "whole_ms": 0},           // and when all of it was unpacked. null when the run ended before,
                                           // or another song took its place
      "loads": [{"at": 30.0,               // each song that was chosen, the first 100. When, in seconds since the start.
                                           // null for the song of the command line, and for all songs with nowhere
                 "on_deck_at": 30.2,       // when it was on the deck for the first time. null when it never was
                 "beats_at": 31.9,         // when it had its beats there for the first time. null when it never did
                 "refused": null,          // why it can't be played
                 "left": false,            // another one was chosen before it could play
                 "mark": "a41f", "beats": "09c2", "file": "whole",   // as in "track" and in "stick"
                 "damaged_frames": 0, "cut": false,        // the file stops before its own end
                 "first_sound_ms": 0, "read_ms": 0, "whole_ms": 0}],
      "temperature": {"start": 0, "max": 0, "end": 0, "from": "cpu-thermal"},   // null when Linux doesn't say
      "clock_mhz": {"min": 0, "max": 0},                       // null when Linux doesn't say
      "throttled": null,                                       // text from the Raspberry Pi, null elsewhere
      "sound": {"frames": 0, "hash": "...", "broken": 0}       // hash only for nowhere
    }

- **`late.blocks`** with `clock` and `card` is the count of `live`, the same as in the Mac window. With `nowhere` nothing can really be late: it counts blocks that took longer than they last in every run. `once` counts those that did in at least one run, and `once_max_us` is the slowest block of any run. The engine does the same work in each run, so such a block usually comes from the computer, but not always. The end code stays 0, and the text says it instead of "nothing was late". `events` lists the first 100: `{"at", "in", "kind", "blocks", "took_us"}`, where `kind` is `took_too_long`, `ready_too_late` or `left_out`.
- **`stood_still_ms`** is time without any sound that isn't in `blocks`: a hole of more than 2 seconds, which `live` takes for a sleeping computer, or one at the very start or end. It must be 0. With `card` it needs more than a tenth of a second to count, because a card isn't that exact.
- **`mark`** and **`beats`** are four letters calculated from the file of the track (for a made-up one, from its sound) and from its beats. `mark` is empty when the file wasn't read to its end. Reports from before 24 December 2026 calculated it in another way, so `compare` takes the same file for another track. `compare` uses them to notice another track or other beats. They are too short to find out which song it is. When another song took the place of the first one before all of it was read, there is no `mark`, and `compare` only warns. It doesn't take a file that couldn't be read for the same track as one that could.
- **`card_errors.xruns`** is how often the card itself said that it ran out of sound. It is counted apart from `late`, because one can happen without the other. `other` counts every other error of the card.
- **`card.refused`** is why the card didn't take our size of block. Then it plays with its own size, which is in `block`. **`card.said`** has the first 20 errors with their time. The same kind comes at most once a second. When 1000 errors come with no block of sound between them, the run stops. Xruns don't count for that.
- **`missing_frames`** is sound that wasn't decoded yet when it was needed ([rule 24](../SPEC.md)).
- **`mixer`** is `null` without `--mixer`. Otherwise it counts the connections and the blocks: `sent`, `full` (the mixer didn't read), `away` (there was no mixer) and `no_room` (the thread that sends was too late). None of them is a fault of the sound, so they don't change the end code.
- **`cpu`** is in percent of one core. `sound_percent` is the thread that makes the sound alone. Both are time of the processor for each second of sound, over all runs.
- **`sections`** are in the order in which they first appear. What a script plays before its first section is called `start`.
- **`allocations`** is how often the thread that makes the sound reserved or freed memory after the first block. It must be 0. `page_faults` are those of the same thread and the same time.
- **`deck_mb`** is the memory of the engine and of `live`, without the track.
- **`hash`** depends on every bit of the sound. The same version, track, script, rate and block give the same hash on the same kind of processor, each time. The size of the block doesn't change the sound of the engine, but presses reach it once per block, so another `--block` can give another hash.
- **`max_at`** is in seconds since the start.

`compare` prints the two values of each number and the change in percent, for the whole and for each section. It warns when the clock of the processor could change between them, which is so with every governor but `performance`. It says so when the two reports can't be compared: another machine, card, rate, block, script, track, beats, length or place where the sound went, or another song or other beats behind a `load`. Then it ends with 2. It warns when something else differs that changes the numbers: busy threads, runs, priority, the cores it could use, the kind of build, the processor features it was built for, Rust or the kernel. It also warns when only one of them got a song behind a `load`, or its beats. It shows `throttled` and the broken numbers in the sound of both. With `nowhere`, it also says whether the two sounds are the same. It ends with 0 otherwise, also when the second one is slower.

`diff` says that two files are the same in every bit, or gives the biggest difference in dB of full volume, where it is, and how loud the whole difference is. It ends with 0 when they are the same, with 1 when they differ, and with 2 when they can't be compared (another length or rate).

## Two versions on a Raspberry Pi 5

Nobody has run this on a Pi yet. [The first start](../pi/README.md#the-first-start) prepares the Pi, builds the player and finds the sound card. What we know about this computer is in [our note](../notes/07-performance.md#7-the-raspberry-pi-5).

**1. Before each comparison.** `engine/pi/pi.sh check` must say that the clock of the processor is steady and that the sound may go before all other work. If not, it shows the command for it. The first of the two is forgotten when the Pi restarts.

**2. Compare.** This builds the version before step 6 and today's, with the same tool, and takes turns: old, new, old, new.

    engine/pi/pi.sh compare --card NAME --minutes 30

`engine/pi/pi.sh cards` says what to write for NAME. Other names go through the sound server of the desktop, which adds its own delays and holes. `--track Song.mp3` plays a song of yours, and `--busy 3` keeps three other cores busy meanwhile. Two times 30 minutes and the short runs take about an hour and a quarter.

**3. Read the answer.** `compare.txt` in the folder that it names has all the pairs. The version we keep must have no late block, no xrun and `throttled=0x0` in 30 minutes. The short runs say how much faster it is.

**4. The bench,** for each version. The first folder is there after step 2:

    engine/pi/pi.sh cargo run --manifest-path target/before-after/engine/Cargo.toml --release -p deck-bench
    engine/pi/pi.sh cargo run --release -p deck-bench

## What it does not do

- It never writes a track's name, path or number into the JSON, so a report can be shared. With `--stick`, the name is in the text.
- It changes nothing on the computer: no governor, no limits. It says what it found, and warns when the governor isn't `performance`.
- It doesn't print, open files or wait on the thread that makes the sound.
