# Power cuts, a pulled stick, and damaged files

**`own-copies` and the corrections survive a power cut at every moment that we tried, on FAT32 and exFAT. But the stick has to be repaired before the next write.** Without a repair, a later `publish` or `add` can say `Ok` and still be lost, or take an older library with it.

What is still possible to lose with `own-copies`:

1. **Writing on a stick that wasn't taken out properly, without a repair.** This happened after a cut (139 of 7,888 moments), and after pulling out an exFAT stick (29 of 450 times). With a repair first, nothing was lost.
2. **The stick can't be read for a moment while `publish` or `add` runs.** The code takes a file that it can't read for a damaged one, and writes over the good copy. When all files are hit, it says `Ok` and the old library comes back later.
3. **A stick that says "saved" too early** loses the newest version, and with many ignored flushes everything.
4. **Two files damaged at once** can hide that something is missing.

`own-copies` never gave a library that was never published, and it never crashed or hung. How sure we are: very sure of 1 and 2, because both can be repeated. Nobody has tried a real stick.

## Power cuts

The test writes down each single write and each flush of 26 steps: libraries that grow and shrink, corrections of three players, and `clear`. Then it builds the disk again as it was at one moment. It takes the writes in order, tears one at 512 bytes, or leaves out random ones that no flush had made safe. Each disk is read closed, repaired and read again, then used again.

"Lost" also counts a correction that was never promised, but could be read after the cut and was gone later. 300 songs, unless it says more.

| Way, disk | Moments | Lost after the cut | Lost after going on | The same, repaired first | Can't be written, even repaired |
|---|---|---|---|---|---|
| `own-copies`, FAT32 | 3,500 | 0 | 71 | 0 | 44 |
| `own-copies`, exFAT | 3,500 | 0 | 60 | 0 | 30 |
| The same, 50,000 songs, FAT32 | 531 | 0 | 5 | 0 | 1 |
| The same, 50,000 songs, exFAT | 357 | 0 | 3 | 0 | 0 |
| `sqlite-copies`, FAT32 | 1,000 | 0 | 27 | 0 | 4 |
| `sqlite-copies`, exFAT | 1,000 | 0 | 11 | 0 | 6 |
| `sqlite-journal`, FAT32 | 1,000 | 28 | 35 | 0 | 5 |
| `sqlite-journal`, exFAT | 1,000 | 5 | 9 | 0 | 3 |
| `sqlite-wal`, FAT32 | 500 | 11 | 11 | 0 | 1 |
| `sqlite-wal`, exFAT | 500 | 2 | 2 | 0 | 2 |

- **Why going on is dangerous:** the folder can reach the disk before the table that says which parts are free. The table then still calls a part free that a file already uses. The next file that is made or grows gets the same part, and one of them is spoiled. Linux uses such a disk without a word. The repair program finds it.
- **What could help:** repair the stick before the first write when it wasn't taken out properly. Or give all files their full size at the very start, so that they never grow. We haven't tried the second.
- **When it can't be written even after a repair:** on FAT32, the cut came while the folder `DECKS` was being made. Someone has to delete that folder. On exFAT, the entry of a new file is torn, and `fsck.exfat` calls the disk clean. Nothing that was promised is lost.
- **A second cut:** 3,753 more moments with `own-copies`. Nothing was lost after the cut. Going on without a repair lost something 10 times. With a repair between the cuts it was 3 times, always a correction that was never promised.
- **The two databases** often can't be read from a closed stick after a cut: `sqlite-journal` in about 180 of 1,000 moments. They first have to write (rule 29).
- **The word `older`:** the last library never got it by mistake after `publish` had said `Ok`. While the next `publish` was cut, `read` gave the last library with `older = true` in 76 of 2,000 moments on FAT32 and 87 on exFAT. It warns of a library that was never finished. Commit `41f07e8` didn't change these numbers.
- **The test sees faults.** We built four bad ways, with 600 moments each. Lost after the cut on FAT32 and exFAT: one file written over in place 120 and 90, no flush 556 and 467, one flush instead of two 314 and 22, a rename 520 and 0. On exFAT the rename only failed after going on, 15 times.

## A stick that lies

Such a stick says "saved" and has only kept it in its memory. 400 cuts for each row, `own-copies`, FAT32. exFAT is nearly the same.

| Last flushes that did nothing | Newest library | The one before | An even older one | None, and it says so | Newest correction lost |
|---|---|---|---|---|---|
| 1 or 2 | 400 | 0 | 0 | 0 | 0 |
| 4 | 375 | 22 | 0 | 3 | 53 |
| 8 | 336 | 49 | 0 | 15 | 103 |
| 16 | 265 | 76 | 20 | 39 | 151 |
| 64 | 160 | 55 | 59 | 126 | 169, and 36 times earlier ones too |

With 2 or more, the corrections also couldn't be read in 1 to 8 of the 400 cuts. One `publish` has four flushes. So the first half of rule 27 holds when the stick forgets at most about one `publish`, and not when it forgets several. More than half of the older libraries came without a warning, because `LIBRARY.NR` was forgotten too.

## Pulled out

The disk gives errors for 100 ms or is gone, while one thread searches and another one reads and publishes. Then it comes back as a new device.

- **Always good:** no crash and nothing that hangs. The search in memory went on. The message is "The stick can't be written: Input/output error".
- **FAT32:** nothing lost in 600 rounds. About 4 of 10 times it could only be written after a repair, when nothing was written after the first error.
- **exFAT, not repaired:** the promised library was gone in 12 of 150 rounds, and in 17 of 300 when the program stopped at the first error. The cause is the one from above: in 300 of these 450 rounds the file system itself was damaged when the stick came back.
- **exFAT, repaired each time before writing:** nothing lost in 450 rounds.
- **Files that can't be read for a moment:** we took the right to read away during one `publish` or `add`. `publish` said `Ok` and the older library came back in 2 of 15 combinations of files. `add` lost corrections in 1 of 7. In a third case only the newest copy can't be read: it is written over, and a power cut then would lose it.

## Damaged files

3,000 songs, 8 kinds of damage, 300 tries for each file: single bits, 8 bytes, cut, longer, zeros over 4 KB and 128 KB, missing, and a file of another age.

- **`own-copies` and `sqlite-copies`, one file:** always the right library or the older one with a warning. No correction was lost.
- **Two files at once:** without a word, the older library came when the newest copy and `LIBRARY.NR` were both missing, or both of another age. Corrections were lost without a word when both new files of a player were missing, cut, or of another age. Since `41f07e8`, the other kinds give a warning.
- **`sqlite-journal` and `sqlite-wal`, one file:** changed bytes and cuts were noticed or did no harm. The library is then lost. A missing file gave "there is nothing". An old file was taken for the right one 300 of 300 times.

## What a real stick can do that this can't

- It moves old data around to tidy its memory. A cut at that moment can damage files that nobody was writing, or several at once.
- It can lose larger pieces than 512 bytes, or come back closed for writing, or not at all.
- macOS writes FAT32 and exFAT in its own order. We only tried Linux 7.0 with its own drivers.

To try on a real one, with an empty stick, for FAT32 and exFAT, at least 50 times each:

1. Run `library-torture write songs=50000 stick=FOLDER`. It prints each step before it begins.
2. Pull the stick out in the middle, or cut the power of its hub. Write down the last step on the screen, `N`.
3. Put it in again. Run `library-torture check songs=50000 stick=FOLDER done=N doing=yes`, before any repair. It must not say `Broken`.
4. Repair it with the program of the system, and check again. Then empty the stick.

## Do it again

Everything runs on GitHub, on disks of 300 MB in memory: [`library-torture.yml`](../../../.github/workflows/library-torture.yml), by hand or on a branch `library-check/torture/...`. Six jobs, at most 16 minutes. These numbers are from commit `5e8facd`, 2026-12-23. **The jobs are red, and must be until losses 1 and 2 are solved.**

These lines stand in the list of a job. The programs refuse to make disks anywhere else.

```sh
cuts way=own-copies format=fat32 moments=2000        # Loss 1: moments 14 and 39 (seed=1). It prints the last writes before each.
cuts way=own-copies format=exfat moments=2000        # Loss 1: moments 69 and 363.
pulled way=own-copies format=exfat rounds=150        # Loss 1 after pulling out. Add repair=yes, and it is gone.
```

These two need no disk, and work anywhere (the first one not as root):

```sh
cargo run --release -p library-torture -- unread way=own-copies               # Loss 2.
cargo run --release -p library-torture -- damage way=own-copies songs=3000    # Loss 4.
```
