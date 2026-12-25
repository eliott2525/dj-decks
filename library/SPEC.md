# The music library

**The program on the Mac finds the beats, the first beat of the bar, the key and the waveform of each track. It keeps what the owner corrected, and writes a USB stick that the player can read and search.**

It grew out of [the trial](../research/library/README.md), which says why each part is made this way. This file has the exact rules, so that builders and test writers agree without seeing each other's work. How it is used: [README.md](README.md).

## The parts

| Folder | Job |
|---|---|
| `types` | The words that all parts share: song, grid, key, correction, library |
| `wave` | Draws the waveform |
| `analyse` | Finds out who a file is, and runs the analyses on many tracks. It keeps nothing |
| `home` | The library on the Mac: what was found, what the owner said, playlists, sticks and backups |
| `stick` | Finds USB sticks and repairs them. Every write on a stick goes through it |
| `store` | The library on the stick, the corrections of the players, and the search |
| `cli` | The command `decks-library` |
| `torture` | Cuts the power in the middle of a write and damages files. Only on disks that it made itself |
| [`endurance`](endurance/README.md) | Plays whole nights on the real deck while the stick is pulled out, comes back and holds damaged files |

The beats come from [`beat-finder`](../engine/beat-finder) and [`bar-finder`](../engine/bar-finder), and the key from [`research/library/key`](../research/library/key), all as they are.

## The waveform

- **W1.** There are 150 columns for each second. Column `n` covers the frames from `n * rate / 150` up to, but without, `(n + 1) * rate / 150`, rounded down. The last one ends with the track. No frame is left out, and none counts twice.
- **W2.** `peak` is the loudest number in the column, left or right, without its sign: `round(255 * x)`, at most 255.
- **W3.** `low` is the sound below about 200 Hz, `mid` is from there to about 2,000 Hz, and `high` is above. A pure note in the middle of one of them is at least 12 dB louder there than in the others.
- **W4.** The three don't come later than the sound. A lone kick that starts in column `n` starts in column `n - 1`, `n` or `n + 1` of `peak` and of `low`. A bass can hide it in `low`, so **a screen compares the beat line with `peak`**. In `peak`, the kick is sure to be in time only when it is more than twice as loud as the bass: a kick of 0.55 on a bass of 0.3 came up to 12 ms late in 12 of 360 tries.
- **W5.** A smaller drawing takes the largest value of the columns that it stands for.
- **W6.** `from_bytes` gives back exactly what `to_bytes` wrote. When a byte is changed, missing or added, it says `Damaged`. It never panics, and never reserves more memory than 100 times the bytes it got.

## Who a song is

- **I1.** The `AudioId` is calculated from the packed sound in the file. New tags, also old kinds of tags at the end of an MP3, AAC or FLAC, a new picture, a new name or another folder don't change it. One other piece of sound does. So does another amount of silence to leave out at the start, because then every beat moves.
- **I2.** Two files with the same sound are one song. It is analysed once. The tags of the file that was found first count.
- **I3.** A new file of the same music, for example a WAV in place of an MP3, is another song. `look_alikes` finds the old one. The program may offer to copy the corrections, and never does it alone: the two can start at another moment.
- **I4.** The files of the owner are only read. Nothing in this folder ever changes, moves, renames or deletes one, or writes into a folder of music.

## The analysis

- **A1.** The analyses run on several songs at once. The order in which songs finish changes no answer.
- **A2.** Each answer is saved as soon as it is there, with the version of its analyser and the number of the decoder. After a stop, a crash or a power cut at any moment, the next run only makes the answers that are missing. A song in progress at that moment is made again.
- **A3.** A song that fails, or an analyser that panics, is written down with the reason. All others go on. The next run doesn't try it again, unless that analyser has a newer version now, the number of the decoder is another one, or the owner asks for it. What failed with the AI model isn't tried again without it.
- **A4.** Before a song is touched, it is written down that it begins. When the program died, the songs that were in progress come last in the next run, one at a time with nothing beside them. One that was in progress at three deaths in a row counts as failed (A3). A stop that the program itself noticed is no death.
- **A5.** A new version of one analyser makes its answers again, and no others. Until the new answer is there, the old one counts.
- **A6.** When `stop` becomes true, no new song begins, and what was finished is saved. It takes at most a few seconds, also in the middle of the AI model.
- **A7.** A file that is gone keeps its answers and corrections, but its song isn't written to a stick. If it comes back, with any name, nothing is analysed again. When a folder that was added isn't there now, can't be read, or has another empty folder in its place, a disk may not be connected. Then nobody knows, and its songs stay as they were, unless they are found in a new place. A folder that the owner emptied is still the same folder on the disk, so its songs are gone. This also counts for an added folder inside another one that is there. The owner can take the folder out of the library when it isn't needed any more. A file that holds other music since the last look counts as gone: its old grid must never go with the new sound.
- **A8.** What the decoder noticed about damage is kept with the song and shown: how many seconds are silent, and whether the file stops too early. A disk that fails for a moment must not look like a damaged file. So after the decoder noticed something, the file is unpacked again, and only two equal results count. Otherwise the next run tries again.
- **A9.** The beats use the AI model when its file is there. Without it, the first beat of the bar isn't known, and that is a doubt. Answers without the model are made again once it is there. Answers with it are never replaced by answers without it.
- **A10.** Looking through a folder again reads only the files that are new or have changed: another size, another time of the last change, or another place on the disk. The owner can ask for all of them. What looks like music and isn't taken is told with the reason: a hidden name, a link to a folder, a song that is only in iCloud, a kind of file that we don't read. The music in our own `DECKS` folder on a stick is a copy, and is passed over.
- **A11.** A file that claims less than 4,000 or more than 768,000 samples in a second is damaged, and isn't unpacked. No music has such a rate, and the waveform of one with 4,000,000,000 took 8 GB of memory.
- **A12.** A run can have a **pace** that changes on the way. It says how many songs may be worked on now, and which ones begin before the others. When fewer may be, each song ends the analysis it is in, and then waits. A song that may have ended the program (A4) never begins before its turn. So the Mac app makes two runs of one job: first the beats without the model, the key and the waveform of every song, and then only the beats with the model (A9). `decks-library prepare` still makes everything in one run.

## Corrections

- **C1.** **What a program found and what the owner said are two separate lists.** No analysis ever reads, changes or deletes a correction. They only come together when something is shown.
- **C2.** The owner's word counts for the whole field: the grid (tempo, first beat and bar together), or the key. No later analysis changes any of it.
- **C3.** The owner can take it back. Then the newest found answer counts again.
- **C4.** Nothing is deleted on the Mac. `history` has every correction ever made.
- **C5.** Each correction has a **stamp**: a count, and the number of the device that made it. A device remembers its largest count itself, on its own disk, and saves it **before** it uses it. So it never uses one twice, also with another stick, after damage, and when it is killed. A device that loses its memory, a Mac that goes back to a backup, and a copy of a library take a new number by chance. The library remembers its place on the disk and the time when its file was made, so a copy is noticed when it is opened. A small file beside it, `library.last`, has the number of the Mac and its largest count, so an older library that is copied over the present one is noticed too. Only a copy of the whole disk, bit by bit, or an older library together with its own small file, isn't noticed then: the first of the two that finds an unknown correction with its own number on a stick takes a new one.
- **C6.** Each correction also says which ones it **replaces**: those that counted for its maker at that moment. The ones that nobody replaces are the *heads*. The head with the largest stamp is shown, in whatever order they come and however often.
- **C7.** Two heads that say different things are a **disagreement**: two devices didn't know of each other. It is shown, and the owner chooses. The choice is a new correction that replaces all of them. Nothing is ever chosen in silence.
- **C8.** Decoders don't agree on where some MP3 files start. So each correction carries the number of the decoder of the device that made it. When it isn't ours, a grid is shown with a warning. Nobody moves it alone. The warning goes away when the owner hears the beats again: a new place for them, or "this is right". Choosing between two devices, copying from another song and changing only the tempo keep the number of the old decoder.
- **C9.** A correction that no deck could use (a tempo outside 1 to 1000, a first beat before the start or after 1,000,000 seconds) is refused, also when it comes from a stick. The Mac also refuses a first beat after the end of the song.
- **C10.** "What is shown is right" is refused when nothing was found yet. Otherwise, "no steady beat" would become the owner's word.

## The library on the Mac

- **M1.** One folder, by default `~/Library/Application Support/dj-decks`, holds one SQLite file with everything that can't be made again, one with the waveforms, and the backups.
- **M2.** Once a day, before the first change, the first file is copied to `backups`, with its date. A copy counts only after it was read again and found whole. The newest 7 stay, and one for each of the 8 weeks before. A library that is damaged is never copied over a good backup, and no backup is deleted then. Once in the life of a library, a copy of today is made again: when it is from before the owner's playlists, and the library now has room for them.
- **M3.** Going back to a backup keeps the present file next to it, with its date, and takes over the corrections and folders from it that can still be read. The owner hears how many corrections are lost, or that nobody can say it. A damaged one only counts as saved when the backup really has it. For this, the library remembers how many of its first corrections it shares with each number that this Mac had before. What was said on this Mac before stays "on this Mac". The owner's own playlists come along too. When both files have one, the one that was changed more often counts, and a deleted one stays deleted. A `decks-library` from before 24 December 2026 doesn't know them: when it goes back to a backup, newer playlists are only in the file that it puts aside.
- **M4.** Two programs can work on it at once. Only one can analyse, or write a stick, at the same moment. The other one hears so at once.
- **M5.** A library that is gone or empty while there are backups is an error. A new one would hide it.
- **M6.** A file can be added alone, without the folder that it is in. It belongs to no playlist of a folder. When a folder around it is added, it belongs to that one.
- **M7.** The owner can take a song without a file out of the library. It is only hidden: its answers, its corrections and its places in playlists stay, and it is there again as soon as a look finds its file, or when the owner takes it in again. A song that has a file can't be taken out, because the next look would find it.
- **M8.** The owner can take a folder out, also one that isn't there. Its songs go along, except those that have a file somewhere else. When it is added again, all is as it was.

## Playlists

- **P1.** Each folder with music in it, below the one that was added, is a playlist with the name of the folders: `Techno / Peak`. The order is that of the file names, with numbers as numbers: 2 comes before 10.
- **P2.** Each M3U or M3U8 file in a folder that was added is a playlist with its order. A song can be there twice. Entries that can't be found are listed.
- **P3.** Playlists point at songs and not at places, so a song that moves stays in its playlists. An M3U file that is gone takes its playlist with it at the next look. One that has moved stays one playlist and still knows its songs: it has the same name and lines, and the lines lead to the same songs. Lines with whole paths lead nowhere after a move. Then its songs count: most of them must be somewhere else than on a missing disk. Two albums can each have an `album.m3u8` with the line `01.wav`, and those never mix.

The owner also makes playlists on the Mac. These are the rules for them:

- **P4.** They belong to what the owner said, like the corrections. No analysis and no look through a folder writes to them.
- **P5.** A playlist is a list of places, and each place has a song and a number. A song can be there several times, when the owner asks for it. The number stays when the place moves, and no other place of this playlist ever gets it, also not after Undo. So a command always means the same place.
- **P6.** A command is saved completely or not at all, also when the program is killed in the middle. Each playlist has a checksum. A damaged one is a damaged library, and never disappears in silence.
- **P7.** A song whose file is gone keeps its place. It is left out of a stick, and it is there again when the file is back.
- **P8.** A name is one line with 1 to 200 letters. No two playlists of the owner have the same one, and capitals make no difference. They come first, in the owner's order. Then come those of folders and M3U files by name, and one of these gets a number when its name is taken: `House (2)`. Signs that nobody can see, such as a space without a width, are taken out of a name.
- **P9.** A deleted playlist can be brought back, to its old place in the order, also after closing the program. An empty one isn't offered: it holds nothing.
- **P10.** Each change can be taken back, as long as nobody has changed the same playlists since then. Otherwise they stay as they are, and the changes before can still be taken back.

## The stick

- **S1.** Everything is in one folder at the top of the stick, `DECKS`. Nothing else on the stick is ever touched. Music goes to `DECKS/MUSIC` under a name that people can read, and waveforms to `DECKS/WAVES`.
- **S2.** We only write on a disk that is a USB stick, a card or an outside disk, that is there now, with FAT32 or exFAT. A folder on any other disk is refused, unless the owner says that it is a test. A disk inside the computer is never touched.
- **S3.** Each file that is written is first opened and then asked on which disk it is. So a stick that is pulled out never means that we write on the disk of the computer.
- **S4.** **Before the first write, the stick is taken off, repaired with the program of the system, and mounted again.** Every time, because nobody can see for sure whether it was taken out properly. Without it, FAT32 and exFAT can give the same part of the disk to two files after a power cut. When the repair fails, nothing is written. Reading needs no repair. In the code, a write needs a value of the type `Ready`, and only a repair or a test gives one.
- **S5.** After an error while writing, nothing more is written until the stick was repaired again.
- **S6.** `publish` is all or nothing. After a crash, a power cut or a stick that is pulled out at any moment, `read` gives the library from before or the new one, complete. Once `publish` has said `Ok`, it is the new one. There are three files, each a whole library with a checksum. A new one goes over the worst, never over the newest good one.
- **S7.** A stick can say that it has saved something when it hasn't. So at the end the stick is taken off, mounted again and read again, and the owner hears whether all of it is there. `check` does the same later, and compares the number of the library with the one that the Mac wrote last on this stick: a smaller one is an older library, and a larger one was written by another Mac, or by a program that was killed before it could note its number. It also tells which songs have no waveform.
- **S8.** `read` never gives a wrong library. When any byte in any file has changed, or a file is cut or missing, it gives a library that was really published (`older` is true when it isn't the last one), or it says `Damaged`. It never panics and never writes. When the newest file and the note with its number are both gone, nothing on the stick can say that there was a newer one.
- **S9.** A file that can't be read for a moment isn't a damaged one. Then nothing is written. Only a file of a player doesn't stop the filling: that needs the libraries alone, and it leaves the file as it is. On FAT32, the driver of Linux can throw away a whole folder when it can't read it for a moment, also when nobody writes. We can't prevent that. The reading of S7 finds what is gone, and the next write repairs the stick and copies it from the Mac again. When the whole folder `DECKS` is gone, the owner hears that corrections of players may be lost with it. exFAT doesn't have this fault.
- **S10.** The music and the waveforms are on the stick, and safe, before a library names them. A file is only taken away when no readable library on the stick names it any more. When there is no room, and S10a allows it, the program first publishes the smaller library until the old ones are gone, then takes the files away, and only then copies.
- **S10a.** While a stick has a library, a new one takes its place only when everything new is there. After a stop, after a song that can't be copied, or without enough room, players still find what they found before, all of it. What was copied by then stays on the stick without being named, and the next writing goes on from there. To make room, the program then only takes away files that the library in use doesn't name. A damaged file that it names isn't written over either: the repaired one goes beside it, and at the end no library on the stick names the damaged one any more. A song longer than 4 GB fits on no stick, so it stays out and doesn't keep the others away. Two cases are different: a stick without a library, and `--in-parts`. There, players find what is there by then.
- **S11.** A song keeps its place on the stick as long as it is there. Its file has a length and a checksum in the library. A song whose copy failed isn't in the library, and the owner hears which ones.
- **S11a.** No song leaves the stick in silence. The writing stops before the first change when a song would go because its folder isn't there now, and when more than half of the songs would go. The owner can say that it is right. Nothing is written either when a music folder of the owner is inside our folder on the stick: its files would leave with the old songs. All songs that will go are told by name before the first change, so that a stop in the middle hides none of them.
- **S12.** Names work on FAT32 and exFAT, on a Mac and on Linux: no signs that one of them refuses, small and large letters are the same, and accents are written in one way.

## Corrections on the stick

- **N1.** A player writes only corrections, and each device only its own files. `add` is all or nothing, like S6. A power cut during `add` never damages an earlier correction. A damaged one is left out and counted, and all others are still read.
- **N2.** Before the Mac writes a library, it takes over all corrections that it finds on the stick, also from a library that another Mac wrote.
- **N2a.** The library on the stick holds **every** correction that the Mac knows, also the replaced ones. With only those that count, a player that still has an older one would show a disagreement that isn't there. One takes about 60 bytes. So each stick is also a copy of all that the owner said.
- **N3.** The Mac takes a correction off the stick one `publish` later: only when the library that was on the stick **before** this one had it already. So one damaged library never hides a correction.
- **N4.** A damaged correction is only cleared away after the owner was told.

## The search

- **F1.** `words` cuts a text at every sign that is no letter and no digit, except that an apostrophe is left out: `Don't` is `dont`. Large letters become small. Accents go away: `É` is `e`, and `ß`, `æ`, `œ`, `ø`, `đ`, `ł`, `ı` become `ss`, `ae`, `oe`, `o`, `d`, `l`, `i`. The small marks that make another sound of a Japanese sign are no accents. Each Chinese or Japanese sign (Han, Hiragana, Katakana) is a word.
- **F2.** A song fits when each word of the question is the beginning of a word in its title, artist or album. The order doesn't matter. No words means every song.
- **F3.** The filters for tempo and for keys that go together use what is shown, so the owner's word counts. A song without a tempo or a key doesn't fit when it is asked for.
- **F4.** Songs come in the order that was asked for. A song without that field comes last. When two are equal, the artist, then the title, then the place in the library decides.
- **F5.** With 50,000 songs, the slowest letter takes at most 10 ms on this server.

## How it is tested

- Everything over a minute runs on GitHub: [`library-build.yml`](../.github/workflows/library-build.yml), started with [`github-test.sh`](github-test.sh).
- Power cuts at every moment between two writes of the disk, on FAT32 and exFAT, with the series that a real day has: music, waveforms, libraries, corrections and clearing.
- Programs that are killed, files that are damaged, sticks that are pulled out or lie, two devices that correct the same song.
- The library, the decoder and the deck together, for whole nights: [endurance](endurance/README.md).
- No number here comes from a real USB stick, a Mac of the owner or a Raspberry Pi, unless it says so.
