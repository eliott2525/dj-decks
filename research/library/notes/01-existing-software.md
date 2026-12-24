# How existing DJ software keeps its library

Read on 23 December 2026, for the prototypes in [SPEC.md](../SPEC.md). Nothing here was run or measured by us.

**What to take.** Keep 150 waveform columns per second in three bands, and one small analysis file per song beside the library. Give each analyser a version. Mount the stick read-only. Keep dated backups on the computer. Search word beginnings over several fields.

**What to change.** rekordbox, Serato, Traktor, Engine DJ and Mixxx protect a hand-made grid with a lock. Without the lock, a new analysis writes over it in rekordbox and Serato. Two separate lists, as in rules 20 to 25, solve this without a switch that someone can forget.

**What to leave.** Two libraries with the same content on one stick. The file path as the identity of a song. One live database file on the stick that is changed in place. GPL and AGPL code, and trained key models whose licence forbids commercial use.

Three things to act on:

- **The start of an MP3 depends on the decoder.** Mixxx corrects Serato's positions by 12, 40 or 60 ms for some MP3 files. A grid made by hand would move by as much if the decoder of the computer and the one of the player disagreed. SPEC.md doesn't mention it (point 3).
- **Published key scores use two different rules.** Some count a fifth on both sides, some on one side only. Rule 5 is the newer, more generous one. Never compare a score of one kind with one of the other (point 4).
- **Replacing a file by renaming is not one step on FAT32 or exFAT.** The torture test should cut the power between those steps (point 7).

**Source** marks what a source says. **We conclude** marks what I make of it.

## 1. The library on a stick

| Program | Library on the stick | Waveforms and grids | File systems |
|---|---|---|---|
| rekordbox, Device Library | [`export.pdb`](https://djl-analysis.deepsymmetry.org/rekordbox-export-analysis/exports.html), a table file with pages of a fixed size, made for very small computers | [`ANLZ0001.DAT`, `.EXT`, `.2EX`](https://djl-analysis.deepsymmetry.org/rekordbox-export-analysis/anlz.html), one set per song | see below |
| rekordbox, OneLibrary | [`exportLibrary.db`](https://rekordbox.com/en/support/faq/onelibrary-7/), beside the older one | not confirmed, see the last section | see below |
| Engine DJ | SQLite: [`Database2/m.db`](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/src/djinterop/engine/engine_library_dir_utils.cpp#L51) | inside the database, in [columns of the track's data](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/src/djinterop/engine/schema/schema_3_0_0.cpp#L513-L520) | [exFAT advised, FAT32; Apple's on Mac only, NTFS on Windows only](https://support.enginedj.com/support/solutions/articles/69000826536-engine-dj-setting-up-your-drive) |
| Serato | [`_Serato_` folder](https://support.serato.com/hc/en-us/articles/227561667-Library-Auto-Backup) on each drive | mostly in the tags of the music file | not looked up |
| Traktor | [one `collection.nml`](https://support.native-instruments.com/support/solutions/articles/69000879494-how-to-restore-the-traktor-track-collection-from-a-backup) on the computer | not looked up | not looked up |
| Mixxx | one SQLite file on the computer, nothing on the stick | [one packed file per analysis](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/library/dao/analysisdao.cpp#L105-L170), outside the database | does not apply |
| OpenDeck | reads the rekordbox stick | corrections stay [on the player](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/grids.rs#L1-L20) | [FAT, exFAT, NTFS, HFS+](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/deploy/pi/usb-automount/opendeck-usb-mount#L42-L50) |

**Source, rekordbox:**

- File systems: FAT32 and exFAT, and HFS+ on a Mac. [Only seven named models read exFAT](https://cdn.rekordbox.com/files/20260317132052/OneLibrary-Compatible-USB-Device-Export-.pdf), the CDJ-3000 among them. The [CDJ-3000 manual that I read](https://cdn01.4wall.com/cms/rentals/files/f6835e4eabc543.pdf) (p. 11, "File format") still lists only FAT16, FAT32 and HFS+.
- The two libraries are [managed separately](https://cdn.rekordbox.com/files/20251021171528/USB_export_guide_en_251007.pdf), and a player writes its history only into the one that it reads. [Converting the old one writes over an existing OneLibrary](https://rekordbox.com/en/support/faq/onelibrary-7/), and playlists that were only there are lost.
- In October 2025, players [showed no tracks or playlists](https://www.pioneerdj.com/en/news/2026/cdj-3000-firmware-ver330-important-notice/) for some people after the change of format. The vendor took the firmware back. No music was deleted.
- An update that is cut off shows an error. Connect the stick again to restart it. If that fails, [copy three files back by hand](https://rekordbox.com/en/support/faq/onelibrary-7/) from a backup that rekordbox made on the computer.
- Pulling the stick while the light blinks: ["management data may be deleted or the USB device may become unreadable"](https://cdn01.4wall.com/cms/rentals/files/f6835e4eabc543.pdf) (p. 34).

**Source, the others:**

- Engine DJ names [forced ejecting, above all during an import or a sync](https://support.enginedj.com/support/solutions/articles/69000815206-engine-dj-fixing-and-preventing-engine-library-corruption), as a cause of a corrupt library. It backs up the computer's database, but not the one on an external drive. The repair is to delete the folder and sync again. It also [advises two separate drives](https://support.enginedj.com/support/solutions/articles/69000826536-engine-dj-setting-up-your-drive).
- An early Engine player [stopped writing waveforms](https://cdn.inmusicbrands.com/denondj/EngineOS/v1_5_3/Release-Note-History-Engine-OS-1_5_3.pdf) (version 1.2.0) when its database came near 4 GB, the largest file on FAT32. Version 5.0 [moved the pictures out of the database](https://support.enginedj.com/support/solutions/articles/69000878658-engine-dj-5-0-release-notes).
- Serato [backs up 15 minutes after opening, then each day](https://support.serato.com/hc/en-us/articles/227561667-Library-Auto-Backup), and keeps only the latest. Traktor [makes a dated copy at each closing](https://support.native-instruments.com/support/solutions/articles/69000879494-how-to-restore-the-traktor-track-collection-from-a-backup). Both are restored by hand.
- Mixxx keeps [a checksum of each waveform file](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/library/dao/analysisdao.cpp#L84-L92). It has 16 bits ([Qt's documentation](https://doc.qt.io/qt-6/qbytearray.html#qChecksum)). I found no check of the database itself.
- To replace such a file, Mixxx writes a copy, [deletes the old one, then renames the copy](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/library/dao/analysisdao.cpp#L269-L300).
- OpenDeck mounts sticks [read-only unless told otherwise](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/deploy/pi/usb-automount/opendeck-usb-mount#L6). Its [test of a pulled stick](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/docs/testing/usb-stick-pull.md) uses software, not a hand.

| Idea | Verdict | Why |
|---|---|---|
| One analysis file per song | **Take** | A damaged file costs one song. Calculated: 50,000 songs at 162 KB are 8.1 GB, too much for one FAT32 file |
| Read-only mount | **Take** | The player can't damage what it can't write. It needs a short writable moment for `add` |
| Dated backups | **Adapt** | Also keep the previous library on the stick (rule 28). No vendor that I read does so |
| Two formats side by side | **Leave** | They drift apart, and the vendor needs a guide to explain it |
| Delete, then rename | **Leave** | A power cut between the two leaves no file under the right name |

## 2. Corrections by hand

| Program | A new analysis | Protection |
|---|---|---|
| rekordbox | [writes over a hand-made grid](https://cdn.rekordbox.com/files/20260807093645/rekordbox7.2.18_manual_EN.pdf) (p. 94) | Analysis Lock, by hand (p. 95); it also stops edits |
| Serato | [writes over manual changes](https://support.serato.com/hc/en-us/articles/14361435885327-Analysis-setting) | lock of the grid, by hand. A read-only file [saves no changes at all](https://support.serato.com/hc/en-us/articles/14361544561167) |
| Traktor | not found in words | [Analysis Lock](https://support.native-instruments.com/support/solutions/articles/69000879524-how-does-analysis-lock-work-in-traktor-pro-): tempo, grid, key and gain, against analysis and against hands |
| Engine DJ | not found in words | [a lock column](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/include/djinterop/engine/v3/track_table.hpp#L205), and [two grids per song: "default" and "adjusted"](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/include/djinterop/engine/v2/beat_data_blob.hpp) |
| Mixxx | [skipped for a locked tempo](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/analyzer/analyzerbeats.cpp#L131-L136). Old results are made again only if a setting says so | the key has no lock |
| OpenDeck | the hand-made grid [always wins](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/grids.rs#L1-L20) | a separate file, `grids.json` |

- **Source, the way back.** In rekordbox, ["Update Collection"](https://cdn.rekordbox.com/files/20260807093645/rekordbox7.2.18_manual_EN.pdf) brings grids and cues from the stick to the computer. The owner has to start it. djay [writes changes to the stick at once](https://help.algoriddim.com/user-manual/djay-pro-mac/preparing-your-music/music-sources/onelibrary). On import, its box "Overwrite existing djay cues and loops" decides for a whole playlist.
- **Source, Mixxx's key.** The format can say that [a key came from the user](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/proto/keys.proto#L7-L11). The [test for a new analysis](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/analyzer/analyzerkey.cpp#L127-L157) doesn't look at it. **We conclude** (from reading, not running) that a key set by hand can be replaced when "re-analyze" is on.
- **We conclude:** Engine and OpenDeck are the closest to rules 20 to 25. Both keep the found grid and the corrected one apart. None of these sources describes a rule for two devices that corrected the same song.

| Idea | Verdict | Why |
|---|---|---|
| The lock | **Adapt** | A correction is itself the lock. No second step |
| Found and corrected apart | **Take** | "Back to the found grid" then costs nothing (rule 22) |
| A version per analyser | **Take** | Mixxx stores [version and settings](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/analyzer/analyzerbeats.cpp#L174-L187) with each result |
| One question for a whole import | **Leave** | Rule 24 settles each field |
| Whole milliseconds for beats | **Leave** | rekordbox [rounds each beat](https://djl-analysis.deepsymmetry.org/rekordbox-export-analysis/anlz.html) to 1 ms. That is 48 frames at 48 kHz |

## 3. The identity of a song

| Identity | Who | What breaks it |
|---|---|---|
| Path | [rekordbox](https://cdn.rekordbox.com/files/20260807093645/rekordbox7.2.18_manual_EN.pdf) ("Updating the file paths of missing music files"), [OpenDeck](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/cuestore.rs#L54-L58), Mixxx | A rename or a move. rekordbox then searches chosen folders |
| File name and length | Mixxx, [to find moved files](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/library/dao/trackdao.cpp#L1854-L1990) | A new file name. Two songs with the same name and length |
| Number in one database | Engine: [number and database together](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/include/djinterop/engine/v3/track_table.hpp#L208-L220) | A database that is made again |
| Data in the music file | Serato, [in its tags](https://support.serato.com/hc/en-us/articles/14361544561167) | A replaced file, a read-only file, a tag editor that drops it |
| Hash of the file | OpenDeck has [a column for it](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/db/src/lib.rs#L29-L30) | Any change of a tag |

- **We conclude:** none of them uses a hash of the sound alone, as rule 12 does. It survives new tags, a new name and a new folder. It doesn't survive another encoding, so rule 25 (`look_alikes`) is needed.
- **Source, the start of an MP3.** Decoders place the start of some MP3 files differently. Mixxx [shifts Serato's positions by 12, 40 or 60 ms](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/track/serato/tags.cpp#L79-L118), depending on how the file was made, and its notes say that cases are missing.
- **We conclude:** an unchanged `AudioId` doesn't promise an unchanged first frame. A new decoder can shift every stored grid, the owner's too, and rule 21 forbids to repair it by analysis. Two ways out: test that the computer and the player give the same frames for MP3 and AAC, and write the decoder's version next to each answer and correction.

Verdict: path **leave**; name and length **adapt**, only as a hint for the owner; hash of the packed sound **take**.

## 4. The key

**How it is scored.** [MIREX](https://web.archive.org/web/20241206211111/https://www.music-ir.org/mirex/wiki/2021:Audio_Key_Detection): 1 for the right key, 0.5 for a fifth, 0.3 for the relative key, 0.2 for the parallel key. The page gives no direction for the fifth. The library `mir_eval` [counts only the fifth above, unless asked](https://github.com/mir-evaluation/mir_eval/blob/main/mir_eval/key.py). It says that counting both sides is what MIREX has done since 2017. So rule 5 is the MIREX rule since 2017.

**Scores on the GiantSteps key set** (604 pieces of electronic music, 2 minutes each), in percent. Compare inside one source only.

| Finder | Right key | Score | Source |
|---|---|---|---|
| Essentia | 30.5 | 44.9 | [Knees 2015](https://archives.ismir.net/ismir2015/paper/000246.pdf), Table 5 |
| QM Key Detector | 39.4 | 52.9 | same |
| KeyFinder | 45.4 | 59.3 | same |
| Mixed In Key 7 | 67.2 | 74.6 | same |
| rekordbox 3.2.2 | 71.9 | 79.6 | same |
| Faraldo's profiles for electronic music, EDMA / EDMM | | 65.6 / 70.1 | [Korzeniowski and Widmer 2017](https://arxiv.org/pdf/1706.02921), Table I |
| Their neural network (CK1) | 67.9 | 74.3 | same |
| Their network of 2018 (AllConv) | 67.9 | 74.6 | [2018 paper](https://ar5iv.labs.arxiv.org/html/1808.05340), Table 2 |
| madmom | | 71.0 | [S-KEY](https://arxiv.org/html/2501.12907v2), Table II |
| S-KEY, 1 million songs | | 72.1 | same |

- Knees 2015 also says that part of the set comes from keys that users had reported as wrong in a shop. **We conclude** that it is harder than a normal collection.
- [Keysh](https://huggingface.co/dmckean44/keysh) (December 2026) reports 71.8 right and a score of 76.0 on this set. On a corrected version, GiantSteps+, its score is 81.9 with the strict rule for the fifth and 83.2 with the generous one. Its author published this, and I found no second source.
- OpenDeck reports [72% the same as rekordbox](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/analysis/src/key.rs#L20-L29) on 226 house tracks. That compares with a program, not with people.

**Licences.**

| Candidate | Code | Trained model or data | In an MIT project? |
|---|---|---|---|
| libKeyFinder | [GPL 3 or later](https://github.com/mixxxdj/libkeyfinder) | none | No |
| Essentia | [AGPL 3, or paid](https://essentia.upf.edu/licensing_information.html) | CC BY-NC-SA 4.0, or paid | No |
| madmom | [BSD style](https://github.com/CPJKU/madmom/blob/main/LICENSE) | [CC BY-NC-SA 4.0](https://github.com/CPJKU/madmom_models/blob/master/LICENSE) | Code only |
| S-KEY | [MIT](https://github.com/deezer/skey) | "only for non-commercial research purposes" | Code only |
| Keysh | [MIT](https://huggingface.co/dmckean44/keysh) | CC BY-NC-SA 4.0 | Code only |

- **We conclude:** none of these trained models can ship with our code. Reading a paper and writing our own finder is open to us.
- **Take** the method of profiles made for electronic music: compare the notes of a song with a typical pattern for each key. Learn our own numbers from tracks that aren't in the test (rule 5). About 65 to 70 on GiantSteps is a fair first aim.
- **Adapt**, later: a small network that we train ourselves. The [Beatport EDM Key Dataset](https://zenodo.org/records/1101082) and [GiantSteps+](https://zenodo.org/records/4153506) are CC BY-SA 4.0. What that means for a model trained on them is a question to settle first.

## 5. The waveform

| Program | Columns per second | Bands | Bytes per column | 6 minutes (calculated) |
|---|---|---|---|---|
| rekordbox [PWV3 / PWV5 / PWV7](https://djl-analysis.deepsymmetry.org/rekordbox-export-analysis/anlz.html) | 150 | one / colour / low, mid, high | 1 / 2 / 3 | 54 / 108 / 162 KB |
| Engine, [detailed](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/src/djinterop/engine/track_utils.hpp#L26-L49) | 105 | not confirmed for new versions | not confirmed | |
| Engine, [overview](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/include/djinterop/engine/v2/overview_waveform_data_blob.hpp) | 1,024 for the song | low, mid, high | 3 | 3 KB |
| Mixxx | [441](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/analyzer/analyzerwaveform.cpp#L62), left and right | all, low, mid, high, [cut at 600 and 4,000 Hz](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/analyzer/analyzerwaveform.cpp#L18-L20) | 8 | 1,270 KB before packing |
| OpenDeck | [about 86](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/analysis/src/waveform.rs#L1-L24) at 44.1 kHz | all, low, mid, high, cut at 200 and 2,000 Hz | 4 | 124 KB |

- **Source:** rekordbox's overview has 1,200 columns, with 3 or 6 bytes each. Engine 5.0 [fixed waveforms that didn't line up with the grid](https://support.enginedj.com/support/solutions/articles/69000878658-engine-dj-5-0-release-notes).
- **We conclude:** rule 6 (150 per second) with `peak`, `low`, `mid` and `high` at one byte each is 216 KB for 6 minutes (calculated). That fits under the 250 KB target without packing.
- **Take** 150 per second and three bands. **Adapt** the height: we keep the loudest number (rule 7). OpenDeck keeps an average (RMS), which can hide one short click. **Leave** 441 per second: six times our size, for a player with one screen.

## 6. Search on the player

- **CDJ-3000, source:** [a keyboard on the screen, several words separated by spaces](https://cdn01.4wall.com/cms/rentals/files/f6835e4eabc543.pdf) (p. 36). It works only in a rekordbox library. In plain folders it shows at most 10,000 files per folder. A song goes into the history after about one minute (p. 41). I found no limit for the library.
- **Engine, source:** players got [words with spaces over several fields](https://cdn.inmusicbrands.com/denondj/EngineOS/v1_5_3/Release-Note-History-Engine-OS-1_5_3.pdf) in 1.2.0, and later a choice of fields and faster search on large drives. Engine 4.0 [repaired a very slow search filter on the Prime 4](https://support.denondj.com/en/support/solutions/articles/69000855869-engine-dj-4-0-release-notes). The vendor [advises at most 50,000 tracks](https://support.enginedj.com/support/solutions/articles/69000815206-engine-dj-fixing-and-preventing-engine-library-corruption) for speed. Version 4.1 [changed the database for speed](https://support.enginedj.com/support/solutions/articles/69000861060), and older versions can't read it any more.
- **Engine, damaged libraries, source:** the same [history](https://cdn.inmusicbrands.com/denondj/EngineOS/v1_5_3/Release-Note-History-Engine-OS-1_5_3.pdf) lists a player that could restart when it read a corrupt database, and large healthy databases that were reported as corrupt.
- **Mixxx, source:** it looks for the text [anywhere in a field](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/library/searchquery.cpp#L207-L230) and has filters such as [`artist:`, `bpm:` and `key:`](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/library/searchqueryparser.cpp#L75-L131).
- **OpenDeck, source:** its folder search [stops at 50,000 files](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/browser.rs#L606-L607). Its database has [a word index over title, artist and album](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/db/src/lib.rs#L87).

**Take** several words in any order, over title, artist and album (rule 35). **Take** 50,000 songs as the test size: two programs use the same number. **Adapt** the filters: tempo and matching key as buttons, not typed. **Leave** search in the middle of a word on the player: it finds more, but it gives more wrong songs for the first letters. **Take** two tests from Engine's list: a damaged library must never stop the player, and a large healthy one must never be called damaged.

## 7. What the storage layer promises

| Layer | What its own documentation or code says |
|---|---|
| SQLite and sticks | Sticks are ["especially pernicious liars"](https://sqlite.org/howtocorrupt.html) about having saved (3.1). A stick pulled soon after "saved" will often give a corrupt database. Bad flash can also damage files that nobody was writing (4.1) |
| SQLite, journal | The `-journal` or `-wal` file [belongs to the database](https://sqlite.org/howtocorrupt.html) (1.3, 1.4). Without it, the database can be corrupt |
| SQLite, WAL | It suffers less from lying sticks, but [needs a third file, `-shm`](https://sqlite.org/wal.html). For read-only media, the page advises the older `DELETE` mode |
| SQLite, WAL bug | Versions 3.7.0 to 3.51.2 have [a rare bug that can corrupt](https://sqlite.org/wal.html) with two connections (section 11). Fixed in 3.51.3, 3.50.7 and 3.44.6 |
| SQLite, settings | In WAL, `synchronous=NORMAL` [can lose the last changes](https://sqlite.org/pragma.html), but stays consistent. `EXTRA` also syncs the folder. `fullfsync` is off by default |
| SQLite, damage | It [assumes that it reads what it wrote](https://sqlite.org/atomiccommit.html). Checksums of 8 bytes per page need [an extension](https://sqlite.org/cksumvfs.html) |
| Linux `rename` | [Atomic for other running programs](https://man7.org/linux/man-pages/man2/rename.2.html). The page says nothing about a power cut |
| Linux `fsync` | It waits until the device says "done". [The folder needs its own `fsync`](https://man7.org/linux/man-pages/man2/fsync.2.html) |
| FAT32 in Linux 6.12 | `fsync` [writes the file and the FAT, then asks the device to flush](https://github.com/torvalds/linux/blob/v6.12/fs/fat/file.c#L186-L200). Rename [changes the new entry, then removes the old one](https://github.com/torvalds/linux/blob/v6.12/fs/fat/namei_vfat.c#L931-L1010) |
| exFAT in Linux 6.12 | `fsync` [writes everything waiting for the device, then flushes](https://github.com/torvalds/linux/blob/v6.12/fs/exfat/file.c#L516-L533). Rename over a file [writes the new name, then deletes the old target](https://github.com/torvalds/linux/blob/v6.12/fs/exfat/namei.c#L1114) |
| exFAT itself | The [specification](https://learn.microsoft.com/en-us/windows/win32/fileio/exfat-specification) has a "dirty" mark (3.1.13.2) and an advised order of writing (8.1). Transactions exist only in TexFAT (1.5) |
| Mount options | FAT has [`flush`](https://docs.kernel.org/filesystems/vfat.html), to write earlier than normal. [exFAT has no such option](https://github.com/torvalds/linux/blob/v6.12/fs/exfat/super.c#L267-L286). After an error, both can switch to read-only |
| macOS | `fsync` [leaves data in the drive's own memory](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/fsync.2.html), and the drive may change the order. `F_FULLFSYNC` asks it to really write |

**We conclude:**

- **Take** new files with new numbers. `publish` writes a whole library under an unused name, syncs the file, then syncs the folder. It never writes over, renames over or deletes the newest good one first. `read` takes the newest one that is whole. This needs no promise from `rename`.
- **Take** our own checksum in every file, so that `read` can tell damage from data (rule 28).
- **Adapt** SQLite: it is safe on the computer's own disk with version 3.51.3 or later. On the stick it can only be a finished file that nobody changes.
- **Take** `F_FULLFSYNC` on the Mac. Rust's own `sync_all` should be checked for this in the source of the version that we use.
- **No program can keep rule 27 on a stick that lies.** "Once `publish` has said `Ok`, it is the new one" holds only if the stick tells the truth. The program can read the library again after it was ejected and connected again. The first half of rule 27, old or new but whole, still holds if the previous one isn't touched. A flash fault that hits other files (4.1) is the exception.

## What I could not find or confirm

- The CDJ-3000 manual came from a rental company's copy, not from the maker's site. I found no maximum number of songs in it.
- The inside of `exportLibrary.db`, and which analysis files OneLibrary uses. I only read that the file exists.
- Engine's detailed waveform in the current version. The number 105 comes from an open-source library that reads Engine's files, as does all of its table layout.
- rekordbox's formats come from the Deep Symmetry project, which worked them out from the files. The maker publishes no description that I found.
- What Traktor and Engine do to an unlocked, corrected grid in a new analysis.
- What any vendor promises after a stick was pulled during a write. They only say not to do it.
- Faraldo's thesis: the download was refused. His scores come from the 2017 paper.
- A key score for current versions from an independent source. The newest numbers come from makers of key finders.
- MIREX's own site has an expired certificate, so I read a saved copy from December 2024.
- Any measurement of how real sticks lose data.
