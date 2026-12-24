# Trying out the music library

**These are throwaway programs. They answer one question before chapter 3 begins: how should we find the key, draw the waveform, analyse many tracks, and keep the library on a USB stick, so that nothing gets lost?**

Nothing here is part of the player, and nothing here is decided. The answers, with the numbers, are in [README.md](README.md). This file says exactly what the programs do, so that builders and test writers agree without seeing each other's work.

## The parts

| Folder | Job |
|---|---|
| `types` | The words that all parts share: song, grid, key, correction, library |
| `key` | Finds the musical key |
| `wave` | Draws the waveform |
| `prepare` | Runs the analyses on many tracks, on the Mac. Keeps the answers and the corrections of the owner in one file, the *master* |
| `store` | Keeps a copy of the library on the stick, and searches it |
| `torture` | Cuts the power in the middle of a write, takes the stick away, and damages files. Only on disks that it made itself |

The engine in `../../engine` is only read. The beats come from `beat_finder::find`, as it is.

## Rules: the key

1. `key::find` gives one of the 24 keys for the whole track, and how sure it is. It gives `None` when there are no notes: silence, only noise, only drums without a pitch, or a file of less than 2 seconds. A kick that falls to one low note has a pitch, so a key may come out.
2. The answer is the same for the same sound at 44.1, 48 and 96 kHz, at half the volume, and with silence before it.
3. A tuning that is up to 40 cents off changes nothing. (100 cents are one semitone.) *Our finder breaks this: [how often](notes/02-key.md#rules-2-3-and-4).*
4. Music that goes up by one semitone gives a key that is one semitone higher, for at least 95 of 100 tracks.
5. We compare with other programs on tracks where people wrote down the key. The tracks used to choose our settings and the ones used for the result are never the same. The score is the usual one of the [MIREX contest](https://www.music-ir.org/mirex/wiki/2021:Audio_Key_Detection): 1 for the right key, 0.5 for a fifth above or below, 0.3 for the relative key, 0.2 for the parallel key.

## Rules: the waveform

6. There are 150 columns for each second. Column `n` covers the frames from `n * rate / 150` up to, but without, `(n + 1) * rate / 150`, rounded down. The last one ends with the track. So the number of columns is `frames * 150 / rate`, rounded up. No frame is left out, and none counts twice.
7. `peak` is the loudest number in the column, left or right, without its sign: `round(255 * x)`, at most 255. A single loud number is never missed.
8. `low` is the sound below about 200 Hz, `mid` is from there to about 2,000 Hz, and `high` is above. A pure note in the middle of one of them is at least 12 dB louder there than in the others.
9. The three don't come later than the sound. A kick that starts in column `n` starts in column `n - 1`, `n` or `n + 1` of `low` too. Otherwise the beat line would seem to be wrong.
10. `overview` and any other smaller drawing take the largest value of the columns that they stand for. Their widths differ by at most one column.
11. `from_bytes` gives back exactly what `to_bytes` wrote. When a byte is changed, missing or added, it says `Damaged`. It never panics, and never reserves more memory than 100 times the number of bytes it got.

## Rules: who a song is

12. The [`AudioId`](types/src/lib.rs) is calculated from the packed sound in the file. New tags, a new picture, a new name or another folder don't change it. One other piece of sound does. So does another amount of silence to leave out at the start: MP3 and AAC files can say how much, and when that number changes, every beat moves.
13. Two files with the same sound are one song. It is analysed once.

## Rules: analysing many tracks

14. The analyses run on `threads` songs at once. The order in which songs finish changes no answer.
15. Each answer is saved as soon as it is there, with the name and the version of its analyser. After a stop or a crash at any moment, the next run only makes the answers that are missing. A song in progress at that moment is made again.
16. A song that fails, or an analyser that panics, is written down with the reason. All other songs go on. The next run doesn't try it again, unless the version of that analyser or the number of the decoder is another one, or the owner asks for it.
17. A new version of one analyser makes its answers again, and no others. Until the new answer is there, the old one counts.
18. When `stop` becomes true, no new song begins. What was finished is saved.
19. A file that is gone keeps its answers and corrections in the master, but isn't in `library()`. If it comes back, with any name, nothing is analysed again. A file that holds other music since the last scan counts as gone, for `prepare` and for `library()`: its old grid must never go with the new sound.

## Rules: corrections

20. **What a program found and what the owner said are two separate lists.** No analysis ever reads, changes or deletes a correction. They only come together when something is shown.
21. The owner's word counts for the whole field. After "this is the grid", all of the tempo, the first beat and the bar are the owner's. No later analysis changes any of it, whatever it finds.
22. The owner can take it back. Then the newest found answer counts again.
23. Nothing is deleted. `history` has every correction ever made, in the order of rule 24.
24. Of two corrections of the same field, the one with the larger count wins, and with equal counts the larger device number ([`settle`](types/src/correction.rs)). It doesn't matter which one arrives first, or how often. This needs two things that `store` and `prepare` can't do alone: a device never uses a count twice, so it must remember its largest one itself. And "larger" only means "later" for a device that has seen the other correction.
25. A new file of the same music, for example a WAV in place of an MP3, is another song. `look_alikes` finds the old one. The program may offer to copy the corrections, and never does it alone: the two files can start at another moment.

25a. Decoders don't agree on where some MP3 files start ([the note](notes/01-existing-software.md#3-the-identity-of-a-song)). So the master writes the number of our decoder next to each answer and each correction. The number goes up when the first frame of any file can move. Then all answers are made again. Corrections stay as they are, and `Master::from_another_decoder` lists the songs that have one. Moving a correction without a word would break rule 21.

## Rules: the library on the stick

26. Everything is in one folder at the top of the stick, `DECKS`. The music itself is never touched.
27. `publish` is all or nothing. After a crash, a power cut or a stick that is pulled out at any moment, `read` gives the library from before or the new one, complete. Once `publish` has said `Ok`, it is the new one. A stick can say that it has saved something when it hasn't. No program can prevent that: then only the first half holds, and only when it forgets a little ([the note](notes/05-power-cuts.md)).
27a. **Before the first write, a stick that wasn't taken out properly is repaired** with the program of the system, for example `fsck.fat` or `fsck.exfat`. Without that, FAT32 and exFAT can give the same part of the disk to two files, and a later write then spoils an older file. `store` can't see or prevent this. Rules 27, 31 and 32 count on it. When the repair fails, nothing is written. Reading needs no repair.
27b. A file that can't be read for a moment isn't a damaged one. Then `publish`, `add` and `clear` give an error and write nothing.
27c. Whoever calls `store` makes sure that the folder is a stick that is there now. `store` only sees a folder, and would write to the computer's own disk.
28. `read` never gives a wrong library. When any byte in any file has changed, or a file is cut or missing, it gives a library that was really published (`older` is true if it isn't the last one), or it says `Damaged`. It never panics. `older` may also be true for the last library: when a newer one was begun and never finished, or when the damage is in two files at once. When the newest file and the note with its number are both gone, nothing on the stick can say that there was a newer one.
29. `read` works on a stick that can't be written to, and never writes.
30. It works on FAT32 and exFAT. There, names don't tell small letters from capital letters, a file has at most 4 GB on FAT32, and there are no links.
31. A player writes only corrections, and each device only its own file or files. `add` is all or nothing in the same way as `publish`. A power cut during `add` never damages an earlier correction. One whose `add` never said `Ok` may be there or not, until a later `add` says `Ok`. A damaged one is left out and counted, and all others are still read.
32. `clear` takes away only corrections that the Mac has in its library. A power cut in the middle of it loses none that the Mac doesn't have.
33. When a library is newer than a correction on the stick, or older, `Library::shown` gives the same: rule 24 decides.

These rules are for the way that we would take, the first of `shelves()`. The others are there to be compared, and may break them. We write down which ones do.

## Rules: the search

34. `words` cuts a text at every sign that is no letter and no digit, except that an apostrophe is left out: `Don't` is `dont`. Large letters become small. Accents go away: `É` is `e`, and `ß`, `æ`, `œ`, `ø`, `đ`, `ł`, `ı` become `ss`, `ae`, `oe`, `o`, `d`, `l`, `i`. The small marks that make another sound of a Japanese sign are no accents: `が` isn't `か`. Each Chinese or Japanese sign (Han, Hiragana, Katakana) is a word.
35. A song fits when each word of the question is the beginning of a word in its title, artist or album. The order doesn't matter, and two words of the question may fit the same word. No words means every song.
36. `bpm` and `goes_with` use what is shown (`Shown`), so the owner's word counts. `goes_with` is [`Key::goes_with`](types/src/key.rs). A song without a tempo or a key doesn't fit when it is asked for.
37. Songs come in the order of `sort`. `Artist` and `Title` compare the words joined with one space. A song with an empty one comes last. When two are equal, the artist, then the title, then the place in the library decides.
38. All ways to search give exactly the same answer.

## What we measure

| What | How | We want |
|---|---|---|
| Key | Score of rule 5 on real music, next to other programs | A number to choose with |
| Waveform | Time for a track of 6 minutes, bytes for each track | At most 1 s, and at most 250 KB |
| Search | 50,000 songs, questions typed letter by letter, on one home server | The slowest letter takes at most 10 ms. A Raspberry Pi 5 may be 4 times slower, and 40 ms still feels immediate |
| First search | From the start of reading to the first answer, and how many bytes come from the stick | At most 1 s of calculation |
| Writing | Bytes and time for a first library, and for a normal day of changes | A number to choose with |
| Power cuts | Every moment between two writes of the disk, on FAT32 and exFAT | No rule broken for the first of `shelves()` |

Times are only taken on a quiet computer. Times from GitHub's machines mean nothing. No number here comes from a real USB stick, a Mac of the owner or a Raspberry Pi.
