# One stick for both players

**A trial for chapter 11. Player A has the stick, and player B plays from it. Nothing is decided: [whether two players share a stick](../DECISIONS.md#still-open) is still open.**

It works between two programs on one computer. The cable between them is pretended, the songs are calculated and are no music, and no port is opened. Nobody has tried it with two real players, a real network cable or a real stick.

## What happens when the cable goes

| The cable goes | What B does | When the cable is back |
|---|---|---|
| Before a song is chosen | It still shows the list, says `Player 1 doesn't answer`, and loads nothing from it | The list is there again, and songs load |
| Before the first second of a song is there | It says `Not loaded: Player 1 doesn't answer`. What was on the deck plays on | The song can be chosen again |
| While the rest of the song comes | It plays what is there. 8 beats before the end of that, it starts a loop of 4 beats. Without beats it stops at that end. The rest is dark in both waveforms ([rule W18](../screen/SPEC.md)) | The rest comes by itself. The DJ leaves the loop when they want, or presses Play |
| After the whole song is there | It plays to the end | The list is there again |

It is the same when A loses its power, or when somebody takes the stick out of A. Then B says `No stick in player 1`. A plays its own song on each time, as long as it has power and all of that song is in its memory.

The first error can come a moment before A has noticed that its stick is out. So B asks for a piece of a song that plays already again for 2 seconds. When only this file is broken, the song ends there after that.

**The beats can come too late for the loop.** A player only trusts the beats of the library when all of the file was compared ([rule D7](../screen/SPEC.md)). Here A does that on its side, at the speed of its stick. When the cable goes before A has said yes, B has no beats, and stops at the end of what is there. The test for this uses a song without beats, and doesn't cut in that short moment.

## One stick, or one for each player

| | One stick in A | A stick in each player |
|---|---|---|
| The stick or the cable goes before loading | B can't load anything new | Only the player with that stick can't. The other one doesn't notice |
| While a song loads | B plays what is there, with the loop when the beats are known | [The same rules](../screen/SPEC.md), but no test here pulls out an own stick in that moment. [`deck-play`](../engine/play/README.md#how-soon-a-song-can-play) was tested so: what was read played on, without beats and so without a loop |
| When it is back | The rest of that song comes by itself | The song has to be loaded again ([rule D10](../screen/SPEC.md)) |
| After all of a song is there | It plays to its end | It plays to its end |

That the rest comes by itself is a proposal. A loose cable between two players is more likely than a DJ who pulls out a stick and puts it back.

## How it works

- **B asks, and A answers.** There are five questions: which stick is there, which files its library has, how long a file is, a piece of a file, and whether a music file is the one that the Mac wrote. None of them writes, so B can't change the stick, whatever it sends.
- **B copies the list, and reads it with the same code as a stick.** So looking and searching need no cable.
- **A song goes into the memory of B while it plays**, with [the loader](../engine/load/src/lib.rs) and [the steps](../screen/shelf/src/bring.rs) that a player with an own stick has. After the last byte, B needs nobody.
- **B compares the checksum over all bytes** with the one in the library. That shows whether a song that came in two halves is the right file.
- **After another export**, B shows the new list. A song that was still coming goes on only if the new library names a file with the same length and checksum. A library is known by the number of its stick, the number of the export and a checksum of all that it says.
- **Nothing on the sound or the screen of B waits for A.** A cable that gives nothing for one second counts as gone, as a stick does.
- **However much B asks**, A answers one question after the other, and reads for one checksum at a time. A music file is only open while one piece of it is read, so the stick is free to be taken out.

| Folder | Is |
|---|---|
| `wire/` | The questions and the answers, and both ends of a line. It uses only the standard library |
| `pair/` | A whole player around it: the real screen, deck, engine and loader, with a pretend sound card. And the test that starts two of them |

It has its own workspace, and nothing in `engine/` or `library/` was changed for it. `screen/` knows that a stick can be in another player: it has the words and the number in the tile for that (rules N3 and N12).

## What was measured

On the shared Linux and Linux ARM machines of GitHub, with the same results on both. The stick is a folder on their disk, and only the cable has a speed. So these are times of the programs and the cable, and not of a stick.

| | |
|---|---|
| B notices a cable that is closed | after 0.3 s |
| B notices a cable on which nothing comes | after 1.3 s |
| The list is there again after the cable is back | 0.02 s |
| A song that can't come any more is refused | after 0.4 s, or 1.4 s when nothing comes |
| A cable of 100 megabits: a song of 9.2 MB can play | after 0.1 s, and all of it is there after 0.85 s |
| A cable of 1000 megabits | after 0.05 s, and 0.13 s |
| The list of 50,000 songs, 11.2 MB | 2.5 s with 100 megabits, 1.6 s with 1000 |

- **While loading.** The cable went when 9.2 of 24 seconds were there. B played to second 7, repeated seconds 5 to 7 three times, and after the cable was back it played on from there to the last frame. There was no silence and no wrong frame. Only the missing 5.5 MB came over the new cable.
- **Without beats** it stopped at second 9.2. When the rest was there, Play went on from that place.
- **After loading**, all frames came out in one piece: with the cable closed, with a silent cable, with A without power, and with the stick out of A.
- **A** played its own song without a gap in each test that leaves it its power.
- **The stick** had the same files, times and bytes after each test.

## Limits

- **A real cable must be joined again by the player.** After one second without an answer, B gives that line up. Here the test brings a new one. A stick in A that stands still for a second does the same.
- **A gives its music to whoever is at the other end.** That is fine for one cable between two players, and not for a network with others on it.
- **Covers and small waveforms don't come over.** Their places in the list stay empty.
- **B can't tell a cable that is out from a player that is off.** For both it says `Player 1 doesn't answer`. Only when A answers that it has no stick, B says `No stick in player 1`.
- **The number of the other player is a guess.** Player 2 borrows from player 1, and any other player from player 2, because A doesn't say its number.
- **When the checksum at the end is wrong**, B only keeps that for the tests. The library names each file by its checksum, so it needs a damaged stick or a fault in the memory.
- **Without a test of their own:** a stick that is exchanged while A reads its library, one that comes back while B still copies the list of another one, and a read that stands still in A.
- Not tried: a real cable, a real stick that is read by both, two real players, a Mac, songs that nobody prepared, and MP3 or FLAC over the cable.

## Try it

    cd link
    cargo run -p deck-pair -- try /tmp/one-stick

It takes less than a minute after building. It writes a pretend stick into that new folder, starts both players, pulls the cable out in the middle of a song and puts it in again, and says what was heard.

`link/github-test.sh` runs all tests on GitHub, on Linux and Linux ARM.
