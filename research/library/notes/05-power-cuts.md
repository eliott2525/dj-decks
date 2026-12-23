# Power cuts, a pulled stick, and damaged files

**Safe: `own-copies` and the corrections. After a power cut at any of 7,886 moments, on FAT32 and exFAT, everything promised was still there and could be read at once.** It stays safe when the stick is repaired before the next write (rule 27a).

What the player and the Mac must do:

- **Before the first write on a stick that wasn't taken out properly: unmount it and repair it.** The player uses `fsck.fat -a` or `fsck.exfat -y`. If the repair fails, it may read and play, but not write.
- **On the Mac, repair FAT32 too, with `fsck_msdos -y`.** macOS 15 repaired our three exFAT disks by itself, but not the three FAT32 ones.
- **After an error from `publish`, `add` or `clear`:** tell the owner, and write nothing more until the stick was repaired.

What can still be lost:

1. **Without that repair:** something was lost after 129 of the 7,886 cuts, and 19 of 450 times after an exFAT stick was pulled out. With the repair, never.
2. **On a stick that says "saved" too early:** the newest version, and everything when it forgets a lot.
3. **When two files are damaged at once:** the newest version, sometimes without a word.

Read errors lose nothing any more (rule 27b). `own-copies` never gave a library that was never published, and never crashed or hung. Nobody has tried a real stick.

**Two checks are red, neither about `own-copies`:** a [repair that failed](#when-the-repair-isnt-enough) with `sqlite-journal` on exFAT, and a [careful rename](#a-rename) on FAT32.

## Power cuts

The test writes down each single write and each flush of 26 steps: libraries that grow and shrink, corrections of three players, and `clear`. Then it builds the disk again as it was at one moment. It takes the writes in order, tears one at 512 bytes, or leaves out random ones that no flush had made safe. Each disk is read closed, repaired and read again, then used again.

300 songs, unless it says more. The third column of numbers breaks rule 27a, so it is counted, but it isn't a failure.

| Way, disk | Moments | Lost after the cut | Lost after going on without a repair | Lost when repaired first | Can't be written, even repaired |
|---|---|---|---|---|---|
| `own-copies`, FAT32 | 3,500 | 0 | 71 | 0 | 44 |
| `own-copies`, exFAT | 3,500 | 0 | 52 | 0 | 30 |
| The same, 50,000 songs, both disks | 886 | 0 | 6 | 0 | 1 |
| `sqlite-copies`, FAT32 | 1,000 | 0 | 27 | 0 | 4 |
| `sqlite-copies`, exFAT | 1,000 | 0 | 7 | 0 | 6 |
| `sqlite-journal`, FAT32 | 1,000 | 28 | 31 | 0 | 5 |
| `sqlite-journal`, exFAT | 1,000 | 5 | 6 | 1, and 8 failed repairs | 3 |
| `sqlite-wal`, both disks | 1,000 | 13 | 13 | 0 | 3 |

- **Why going on is dangerous:** the folder can reach the disk before the table that says which parts are free. The table then still calls a part free that a file already uses. The next file that is made or grows gets the same part, and one of them is spoiled. Linux uses such a disk without a word. The repair program finds it.
- **A second cut:** 3,753 more moments with `own-copies`. Nothing was lost after the cut, and nothing when the stick was repaired after each one. Without any repair it was 6 times.
- **The two databases** often can't be read from a closed stick after a cut: `sqlite-journal` in about 180 of 1,000 moments. They first have to write (rule 29).
- **The word `older`:** the last library never got it by mistake after `publish` had said `Ok`. While the next `publish` was cut, `read` gave the last library with `older = true` in 76 of 2,000 moments on FAT32 and 87 on exFAT. It warns of a library that was never finished (rule 28).
- **The test sees faults.** We built four bad ways, with 600 moments each. The library was lost this often on FAT32 and exFAT, in the checks that count: one file written over in place 116 and 90, no flush 542 and 431, one flush instead of two 314 and 11, a rename without a last flush 454 and 0.

### A rename

Many programs write a new file, flush it, and rename it over the old one. 600 moments for each number:

| What is flushed after the rename | FAT32, lost after the cut | FAT32, lost after the repair | exFAT, lost after the cut or the repair | exFAT, lost after going on without a repair |
|---|---|---|---|---|
| Only the folder (`bad-rename`) | 520 | 520 | 0 | 15 |
| The file again, then the folder (`rename-and-flush`) | 9 | 15 | 0 | 16 |

- **Nearly all of the 520 come from a missing flush, not from the rename.** On FAT32, Linux only notes the new entry of the file in memory, and a flush of the folder doesn't write it. So the library was gone even after `Ok`.
- **The 15 come from the rename.** It frees the place of the old file and changes the folder, in separate writes. In the three disks that we looked at, the writes had arrived out of order: the old name was still there, but its place was already free. The repair then emptied or shortened that file.
- **On exFAT, the careful rename lost nothing after a cut.** There, our only reason against it is that exFAT doesn't promise it.

### When the repair isn't enough

We looked closely at a few disks of each kind:

- **FAT32, 45 moments of `own-copies`:** the first `publish` was cut while it made the folder `DECKS`. The folder can't be read, and someone has to delete it. Nothing that was promised is lost.
- **exFAT, 30 moments of `own-copies`:** the entry of a new file crosses two sectors of 512 bytes, and only one was written. `fsck.exfat` 1.2.2 calls the disk clean, but no file can be made. All promised files are good. macOS repaired the one that we tried there.
- **exFAT, 8 moments of `sqlite-journal`:** also a torn entry. Here `fsck.exfat -y` says "corrupted", repairs nothing and ends with 4. The test counts that as a failure without looking further. On the three disks that we tried again, the library and the corrections could still be read and written. **We leave the job red: rule 27a needs a repair that works.** It didn't happen in the 7,886 moments of `own-copies`.

### On a Mac

We took six of the disks where Linux had lost something or couldn't write, three of each kind, and attached them as images with `hdiutil`. One try, on macOS 15.8.3 on GitHub:

- **exFAT:** macOS repaired the disk while it mounted it. Then nothing was lost, and the disk was clean.
- **FAT32:** macOS mounted the disk for writing, without a word and without a repair. Nothing was lost, but one file had a length and no place on the disk, also after the next writes. Only its second copy saved it.
- **Repaired first with `fsck_msdos -y` or `fsck_exfat -y`:** all six were clean, and nothing was lost.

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
- **exFAT, not repaired:** the promised library was gone in 4 of 150 rounds, and in 15 of 300 when the program stopped at the first error. In 275 of these 450 rounds the file system itself was damaged when the stick came back. An earlier run gave 29 instead of 19.
- **exFAT, repaired each time before writing:** nothing lost in 450 rounds.

## Damaged files

3,000 songs, 8 kinds of damage, 300 tries for each file: single bits, 8 bytes, cut, longer, zeros over 4 KB and 128 KB, missing, and a file of another age.

- **`own-copies` and `sqlite-copies`, one file:** always the right library or the older one with a warning. No correction was lost.
- **Two files at once:** without a word, the older library came when the newest copy and `LIBRARY.NR` were both missing, or both of another age. Corrections were lost without a word when both new files of a player were missing, cut, or of another age. The other kinds give a warning.
- **Files that can't be read for a moment (rule 27b):** we took away the right to read them, in all 29 combinations for `publish`, `add` and `clear`. Each gave an error, wrote nothing, and later all was right. The price: a file that can never be read again stops all writing, until someone deletes it.
- **`sqlite-journal` and `sqlite-wal`, one file:** changed bytes and cuts were noticed or did no harm. The library is then lost. A missing file gave "there is nothing". An old file was taken for the right one 300 of 300 times.

## What a real stick can do that this can't

- It moves old data around to tidy its memory. A cut at that moment can damage files that nobody was writing, or several at once.
- It can lose larger pieces than 512 bytes, or come back closed for writing, or not at all.
- macOS writes FAT32 and exFAT in its own order. All cuts were made while Linux 7.0 was writing.

To try on a real one, with an empty stick, for FAT32 and exFAT, at least 50 times each:

1. Run `library-torture write songs=50000 stick=FOLDER`. It prints each step before it begins.
2. Pull the stick out in the middle, or cut the power of its hub. Write down the last step on the screen, `N`.
3. Put it in again. Run `library-torture check songs=50000 stick=FOLDER done=N doing=yes`, before any repair. It must not say `Broken`.
4. Repair it with the program of the system, and check again. Then empty the stick.

## Do it again

Everything runs on GitHub, on disks of 300 MB in memory: [`library-torture.yml`](../../../.github/workflows/library-torture.yml), by hand or on a branch `library-check/torture/...`. Six jobs, at most 14 minutes. The numbers are from commit `24cdafd`, 2026-12-23, where only `Databases, exFAT` was red. The two renames ran again in two jobs with commit `6fb0d13`, which adds the careful one. Since then `Databases, FAT32` must be red too. SQLite doesn't write the same each time, so its numbers change a little.

These lines stand in the list of a job. The programs refuse to make disks anywhere else.

```sh
cuts way=own-copies format=fat32 moments=2000        # Loss 1: moments 14 and 39 (seed=1). It prints the last writes before each.
cuts way=own-copies format=exfat moments=2000        # Loss 1: moments 69 and 363.
cuts way=sqlite-journal format=exfat moments=1000    # The repair that fails: moments 214, 468 and 476.
cuts way=rename-and-flush format=fat32 moments=600   # The careful rename: moments 269, 367 and 531.
pulled way=own-copies format=exfat rounds=150        # Loss 1 after pulling out. With repair=yes it is gone, and a loss is a failure.
```

These two need no disk, and work anywhere (the first one not as root):

```sh
cargo run --release -p library-torture -- unread way=own-copies               # Rule 27b.
cargo run --release -p library-torture -- damage way=own-copies songs=3000    # Loss 3.
```
