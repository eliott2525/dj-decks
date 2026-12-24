# The library on the stick, and the search

**Take whole new files in our own small format, and search them in memory.** The rules are in [SPEC.md](../SPEC.md) (24 and 26 to 38), and the code is in [`store`](../store).

- **Storing:** `own-copies`, the first of `shelves()`. The stick holds three files, 9.3 MB each for 50,000 songs. Each is a complete library: the newest one, and the two before it. A new version is written over the worst file, and never over the newest good one. So the newest exists once. When it is damaged, the one before it counts, and `older` says so.
- **Searching:** `memory`, the first of `searches()`. It is one plain pass over all names, without an index. The slowest of 11,556 typed letters took 1.8 ms.

How sure we are:

- **The search: very sure.** It is the simplest way, and it was more than ten times faster than the others at their slowest.
- **Whole copies instead of a database that changes in place: sure of the reason.** One damaged byte can cost a single database, and here the version before it is left. [Power cuts](05-power-cuts.md) were tested by someone else. Nobody has tried a real stick.
- **Our own format instead of SQLite inside the copies: a close call.** Both are equally safe, because the same code writes them. Ours needs no SQLite in the player and is read faster. With SQLite, other programs could open the content.

## Storing

50,000 songs, 5 changed days of `next_day`, middle value. How it was measured is [below](#do-it-again).

| | `own-copies` | `sqlite-copies` | `sqlite-journal` | `sqlite-wal` |
|---|---|---|---|---|
| What it is | Whole files, own format | Whole files, a database inside | One database, changed in place | The same, with a write-ahead log |
| First library | 9.3 MB, 0.23 s | 9.6 MB, 0.28 s | 9.6 MB, 0.25 s | 19.3 MB, 0.48 s |
| A normal day, written | 9.3 MB, 0.33 s | 9.6 MB, 0.24 s | 0.25 MB, 0.20 s | 0.26 MB, 0.19 s |
| Separate writes on that day | 3 | 3 | 123 | 105 |
| Flushes for the first library and 5 days | 27 | 27 | 39 | 42 |
| Read and check all of it | 0.07 s | 0.14 s | 0.10 s | 0.09 s |
| Space on the stick | 28 MB | 29 MB | 9.7 MB | 9.7 MB |
| One damaged or missing file | An older copy, or the right one | The same | The library is lost | The library is lost |
| Reading after a power cut, without writing | Yes | Yes | No | No |

The times are from the computer's own disk. On a stick they will be longer. Calculated: 9.3 MB take 0.9 s at 10 MB/s. That is the price for never touching the good copy, and it is small.

What the others break:

- **`sqlite-journal` and `sqlite-wal`:** in a small library of 25 songs, one changed bit cost everything in 115 of the 405 places that we tried (rule 28 allows `Damaged`, but there is nothing older to go back to). SQLite itself doesn't look for such damage. We only see it because we added a checksum over the content. After a power cut, SQLite has to repair the file before anyone can read it, so `read` has to write (rule 29).
- **`sqlite-copies`:** nothing that we know of.

The settings for SQLite: version 3.55.0, which has the repair of the WAL fault in [note 01](01-existing-software.md). `synchronous = EXTRA`, `fullfsync = ON`, `checkpoint_fullfsync = ON`, and only changed rows are written.

### Why it survives

- **No rename and no delete.** FAT32 and exFAT promise neither as one step. The copies are `LIBRARY.1`, `.2` and `.3`, and they stay.
- **The content decides.** Each copy starts with a turn, which goes up by one each time, and a checksum over all of it. A half-written copy has a wrong checksum, in whatever order the disk wrote its parts.
- **A small note, `LIBRARY.NR`, says which turn was finished last.** Without it, nobody would see that the newest copy is missing. It never decides which copy is read.
- **Two flushes for each file.** The first is for the content and the length. The second is for the folder, because FAT32 and exFAT keep the name, the length and the start of a file there.
- **On a Mac, `File::sync_all` is enough.** We read the source of Rust 1.100.1: it calls `F_FULLFSYNC`, which also empties the memory inside the disk. On GitHub's Macs, FAT32 and exFAT images accept that for folders too. SQLite only does that with `fullfsync = ON`.
- **It works on real FAT32 and exFAT.** The tests of the stick pass on disk images of both, under Linux and under macOS 15.
- **A full stick is no danger.** We filled FAT32 and exFAT images and went on writing. When there is no room, `publish` and `add` give an error, and everything that was safe before is still there.
- **Short names in capital letters.** On FAT32 such a name takes one entry in the folder. A longer one takes several, and the power can go between them.

### Corrections

Each device has three small files, for example `0000002A.C1`. `add` leaves the newest good one alone and writes the two others, one after the other. So each correction is there twice, and one damaged file loses nothing. A record is never added to the end of a file: it would share a block of the disk with older ones.

- One correction takes at most 55 bytes. With 1,000 of them, one `add` writes 110 KB, with 4 flushes.
- When two of the files are damaged, each correction that is still good is found by its own checksum. The rest are counted.
- That count stays until `clear`. The Mac must tell the owner before it calls `clear`.

## Searching

50,000 songs, 1,000 searches typed letter by letter: artists, titles, both, words that nothing has, single letters, wrong letters taken back, and filters for tempo and key. Each way had 9 seconds, so the slow ones only did the first part of the list.

| | `memory` | `fts5` | `like` |
|---|---|---|---|
| Letters measured | 11,556 | 6,038 | 416 |
| Middle | 0.25 ms | 0.48 ms | 32 ms |
| 99 of 100 | 0.9 ms | 12 ms | 38 ms |
| Slowest | 1.8 ms | 22 ms | 42 ms |
| Calculated for a Raspberry Pi 5, 4 times slower | 7 ms | 89 ms | 168 ms |
| Making it ready | 0.12 s | 0.42 s | 0.21 s |
| Its own file | None | 8.3 MB | 6.0 MB |
| Goes on without the stick | Yes | No, if the file is there | No, if the file is there |

- **We want at most 10 ms for the slowest letter.** Only `memory` does that.
- **Why FTS5 is slow at times:** one letter fits thousands of songs. It finds them quickly, but then it has to count and sort them all. We didn't tune it further. A fourth way wasn't needed.
- **All three gave the same answer** to 6,300 random questions on 5 random libraries, and so did a slow, literal version of the rules in the test.

### The first search

From an empty start, with the file already in the computer's memory:

| | Time | From the stick | Calculated, 25 MB/s | Calculated, 100 MB/s |
|---|---|---|---|---|
| `own-copies`, then `memory` | 0.13 s | 9.3 MB in 6 reads | 0.37 s | 0.09 s |
| `sqlite-copies`, then `memory` | 0.19 s | 9.6 MB in 7 reads | 0.38 s | 0.10 s |
| `fts5`, file made by the Mac | 0.01 s | 1.5 MB in 372 reads | 0.06 s | 0.01 s |
| `like`, file made by the Mac | 0.01 s | 4.1 MB in 1,004 reads | 0.16 s | 0.04 s |

The calculated times are only for reading, and count nothing for each separate read. The two SQLite files start sooner because they check nothing, so a damaged file could give a wrong answer (rule 28).

### Memory

`memory` takes 4.3 MB for 50,000 songs. Together with the library itself, the program grew by 35 MB. That is about 1 % of a computer with 4 GB.

## Not known yet

- How long a real stick takes, and what it does when it is pulled out. A stick that says "saved" too early can lose the newest version. The one before it stays whole.
- When a correction is made during play, the list sorted by tempo has to be made again. The interface has no step for that yet. Making everything again takes 0.12 s.

## Do it again

In `research/library`. The times come from one run of 40 seconds on a shared home server, with nothing else building: Intel Core i5-10505, load 1.3 before and after, release build, 2026-12-23. The flushes were counted with `strace` on GitHub.

```sh
cargo test -p library-store
cargo run --release -p library-store --example timings -- 50000 target/timings
strace -f -e trace=fsync,fdatasync target/release/examples/timings 50000 SOME_FOLDER store own-copies

# The tests of the stick on a real disk image. For exFAT: mkfs.exfat and -t exfat.
truncate -s 300M disk.img && mkfs.vfat -F 32 disk.img && mkdir disk
sudo mount -o loop,uid=$(id -u),gid=$(id -g) -t vfat disk.img disk
LIBRARY_STICK=$PWD/disk cargo test -p library-store --test stick
# This one fills the disk, so give it a small image, of 40 MB.
LIBRARY_FULL_STICK=$PWD/disk cargo test -p library-store --test full
```
