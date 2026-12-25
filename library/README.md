# The music library

**`decks-library` is a command for the Mac. It looks through folders of music, finds the beats, the first beat of the bar, the key and the waveform of each song, and writes a USB stick for the player. What you correct is kept apart, so a new analysis never deletes it.**

It only reads your music. It writes in two places: its own folder, and the folder `DECKS` on the stick.

## Your first evening with it

```sh
decks-library prepare ~/Music/DJ          # looks, and analyses. Ctrl-C stops it, and the same command goes on later
decks-library list --check                # songs that you should look at, and why
decks-library show "name of a song"        # everything about one song
decks-library correct 3fa9c04d --first 0.52 --bpm 121.3
decks-library sticks                      # the sticks that are there
decks-library write "MY STICK"            # repairs it, writes it, reads it again, and ejects it
```

**When a disk with music isn't connected,** `prepare` says so and keeps its songs. `write` then stops before it takes one of them off the stick. **Files that look like music and aren't taken** are listed with the reason, for example a link to a folder, or a kind of file that we don't read (OGG, OPUS, WMA).

After a night of playing, put the stick in again. `write` first takes over what you corrected on the players. `fetch` does only that. `decks-library help` lists everything.

**The stick:** it must have FAT32 or exFAT. `write` never formats it, and never touches anything outside its own folder `DECKS`. It does take the stick off, repairs it with the program of the system, and mounts it again. Without that, a stick that was once pulled out can spoil new files.

**Take exFAT when you can choose.** When a FAT32 stick has no contact for a moment, the driver of Linux can throw away whole folders on it, even when it only reads. Our player will use Linux. `check` notices it, and `write` repairs the stick and brings the songs back from the Mac. In the worst case, what you corrected on a player since the last `write` or `fetch` is lost.

**The first beat of the bar** needs the AI model Beat This! (83 MB, MIT licence). `prepare` says where to get it when it isn't there. Everything else works without it.

**A long run:** `caffeinate -i decks-library prepare FOLDER` keeps the Mac awake.

**To hear what is on it** without a Mac window, on Linux or a Mac: [`deck-play`](../engine/play/README.md#a-stick-from-the-mac) finds a song on the stick and plays it with its beats.

    decks-library write some-folder --test-folder        # an ordinary folder instead of a stick
    deck-play find some-folder                           # what the player sees
    deck-play keys --stick some-folder words of a name

`cargo test -p decks-library --test player`, in this folder, does that whole way by itself, with silence and made-up sounds: prepare, correct, write, find, play, rename, prepare again. It checks in the sound that a loop begins on the right beat, to the exact frame. [`player-on-images.sh`](player-on-images.sh) does the same with FAT32 and exFAT in image files, on GitHub's machines. **Not tried: a real stick, a Mac, a Raspberry Pi.**

## How it works

1. **A song is its sound.** We calculate a number from the packed sound in the file, without the tags. So a new name, a new folder or a new cover changes nothing. Another file format is another song, and the program tells you when two look alike.
2. **Two lists.** One has what the programs found. The other has what you said. They only come together when something is shown, and then your word counts. You can take it back, and nothing that you ever said is deleted.
3. **Two devices, no clock.** Each correction says which older ones it replaces. When the Mac and a player change the same song without knowing of each other, neither replaces the other. The program shows both, and you choose: `disagreements` and `choose`. A copy of the library on a second Mac counts as another device.
4. **Three libraries on the stick.** Each is complete and has a checksum. A new one is written over the worst of the three, and never over the newest good one. So after a power cut at any moment, the old one or the new one is there, whole.
5. **The music comes first.** A library only names files that are already safe on the stick. Old files go only when no library names them any more.

The exact rules are in [SPEC.md](SPEC.md). Why it is made this way, and what else we tried: [the trial](../research/library/README.md).

## Where things are

| On the Mac | Holds |
|---|---|
| `~/Library/Application Support/dj-decks/library.sqlite` | Everything that can't be made again: your corrections, the songs, the answers |
| `waves.sqlite`, beside it | The waveforms. They can be drawn again |
| `library.last`, beside it | How far this Mac has counted its corrections. With it, the program notices when somebody puts an older library back by hand |
| `beat_this.onnx`, beside it | The AI model, when you put it there |
| `backups`, beside it | A copy for each day that something changed: the newest 7, and one for each of the 8 weeks before |

`--library FOLDER`, or the variable `DECKS_LIBRARY`, chooses another place.

## Playlists

Each folder with music is a playlist, and so is each M3U or M3U8 file. rekordbox can write its playlists as M3U8. The program doesn't read rekordbox itself.

You make your own playlists in [the Mac app](../mac/README.md#playlists-and-covers). They are in the library with your corrections, a stick gets them too, and no analysis touches them ([rules P4 to P10](SPEC.md#playlists)).

## Building it

```sh
cargo build --release -p decks-library    # in this folder: target/release/decks-library
library/github-test.sh                    # from the top of the repo: all tests, on GitHub's Linux machines
```

[`library-mac.yml`](../.github/workflows/library-mac.yml) builds it for a Mac with an Apple processor. **Nobody has run it on a Mac, or with a real stick, yet.**
