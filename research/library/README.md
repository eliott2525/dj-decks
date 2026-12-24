# The music library, tried out

**Question:** how should the Mac prepare the music, and how should it reach the players without losing the owner's work?

These are throwaway programs that prepare [chapter 3](../../ROADMAP.md). Chapter 2 is still the current one, and nothing here is decided. The exact rules are in [SPEC.md](SPEC.md).

## What we advise

| Part | Take | Measured | How sure |
|---|---|---|---|
| Key | Our own small finder, without AI | Right for 67.5% of 604 pieces that weren't used to build it. libKeyFinder: 60.4%. S-KEY, a neural model: 64.4%. Published for the same pieces: Mixed In Key 68.0%, Traktor 62.5%, an old rekordbox 71.9% | Good enough to choose. One in three is still wrong, so a correction must take one click |
| Waveform | 150 columns a second, 4 bytes each: peak, low, middle, high | 216 KB for 6 minutes | Sure of the format. The owner should look at it on the real screen |
| Who a song is | A hash of the packed sound, without the tags | New tags from six programs, a new name and a new folder keep it | Sure for made-up files. Files from shops can hold surprises |
| Corrections | What a program found and what the owner said are two separate lists | 1,379 stops without warning lost nothing | Very sure |
| Library on the Mac | One SQLite file. The analysis runs at night and can be stopped at any moment | 500 tracks in 4 minutes on 4 threads (calculated from 4 tracks), without the AI model for the beats. With it, 2.4 hours | Sure, but not measured on a Mac |
| Library on the stick | Three files, each a whole library with a checksum: the newest one and the ones before it. A new one goes over the worst, never over the newest good one | Power cuts at 7,886 moments on FAT32 and exFAT: nothing was lost, when the stick was repaired before the next write | Sure of the reason. **Nobody tried a real stick** |
| Search on the player | A plain pass over all names in memory | 50,000 songs: the slowest of 11,556 typed letters took 1.8 ms. We wanted at most 10 | Very sure. Calculated for a Raspberry Pi 5: 7 ms |

## What a program can't do alone

**After a power cut, or when a stick was pulled out, the stick must be repaired before anything is written to it.** FAT32 and exFAT can otherwise give the same part of the disk to two files. Without a repair, a later write spoiled the library or a correction after 129 of the 7,886 cuts. With the usual repair program first, it was 0. So the player and the Mac both have to do that before they write. On GitHub's Mac, macOS repaired three exFAT disks by itself, and mounted three FAT32 disks without a word (one try). When the repair fails, the player may read and play, and must not write. Reading needs no repair.

A stick can also say "saved" when it hasn't saved yet. Then the newest library can be lost, and with a very bad stick all of them. The same holds for one damaged byte in the newest library: the player shows the one before it, and says so. The Mac has everything and can write the stick again. Only a correction that the Mac hasn't fetched yet would be lost, and each of those is on the stick twice.

**"The last word wins" isn't always the newest word.** There is no clock that we can trust, so each correction has a count. When the Mac and a player both correct the same song and haven't seen each other's work, the larger count wins, and that can be the older one. No correction is deleted, but the wrong one can be shown.

## Why not the usual ways

| Other way | Who does it | Why not |
|---|---|---|
| A lock that protects a corrected grid | rekordbox, Serato, Traktor | A forgotten lock loses the work. Two lists need no lock |
| One database on the stick that changes in place | Engine DJ | In a small library of 25 songs, one changed bit cost everything in 115 of 405 places that we tried. Nothing older was left to go back to. It writes much less on a normal day: 0.25 MB against 9.3 MB |
| Write a new file, then rename it | Mixxx, for its waveforms | FAT32 and exFAT don't promise that as one step. Even with every flush, it lost something in 9 of 600 cuts on FAT32, and in 15 after a repair. On exFAT it lost nothing. Without the last flush it was 520 on FAT32 |
| SQLite files inside the three copies | Nobody that we know | Just as safe, and other programs could open it. It needs SQLite in the player and reads slower. A close call |
| A search index (SQLite FTS5) | OpenDeck | 22 ms for the slowest letter in our own version of it, and one more file |
| The path as the identity of a song | rekordbox, OpenDeck | A new folder name loses the song |
| A trained key model, libKeyFinder or Essentia | Mixxx uses libKeyFinder | The models that we found forbid use in a product that is sold. The other two are GPL and AGPL |

The sources are in the first note.

## The notes

1. [How existing DJ software keeps its library](notes/01-existing-software.md)
2. [The key](notes/02-key.md)
3. [The library on the stick, and the search](notes/03-stick-and-search.md)
4. [The waveform and the night of analysis](notes/04-waveform-and-batch.md)
5. [Power cuts, a pulled stick, and damaged files](notes/05-power-cuts.md)

## What chapter 3 should do better

- **Let each device remember its own largest count.** The prototype takes it from the stick. With another stick, or after damage, it can use a count twice, and then the older correction can win. An independent reviewer made both happen.
- **Let each correction say which one it replaces.** Then the Mac sees when two don't know of each other, and can ask the owner. Not tried.
- **Take corrections off the stick one `publish` later.** Then a damaged newest library never hides a correction.
- **Keep dated backups of the one file on the Mac.** Everything depends on it. Traktor does this at each closing.
- **Check that the folder really is a stick.** When a stick is gone but its folder is still there, `add` writes to the computer's own disk and says `Ok`.
- **Bring playlists from the Mac.** Only the made-up libraries have some. The file on the Mac doesn't yet.
- **Keep what the decoder says about damage.** The prototype forgets it, so a song that is cut short gets its answers and nobody hears of it.
- **Let `deck_decode` say how much silence it leaves out.** `prepare` uses two of its files directly today.
- **Send the number of the decoder with each correction.** Otherwise a player with an older decoder can put a grid in the wrong place.
- **Write down when a song is begun.** One that kills the whole program would be tried again each night, and block the others.
- **Compare the beat line with the peak** of the waveform. A bass note can hide the start of a kick in the low sounds.
- **Read the stick again after it was ejected and put back.** Only that shows whether it told the truth about saving.
- **Take care with music that is out of tune.** 40 cents change the key of 10 to 15% of real tracks. We wanted none.

One fault in the engine: `deck_decode` plays a picture in an APE tag at the end of an MP3 as sound. The start doesn't move.

## Questions for the owner, when chapter 3 begins

- Is a key useful that is right two times out of three, when the program says which ones it isn't sure of? Those that it is sure of are right for 79%.
- Does the waveform look right with your own music?
- May the player write corrections to the stick? These programs assume that it may, in small files of its own.

## What nobody has tried

A real stick, a Mac of the owner, a Raspberry Pi, and the owner's own music. The times come from one home server. The power was cut on disks that were made of files, while Linux was writing. Two checks of the power-cut workflow are red, both for ways that we don't advise: [which ones, and why](notes/05-power-cuts.md).

## Run the tests

```sh
research/library/github-test.sh              # everything, on GitHub's machines
cd research/library && cargo test -p library-store   # one part, here
```

The power cuts have a [workflow of their own](../../.github/workflows/library-torture.yml). Each note says how to repeat its numbers.
