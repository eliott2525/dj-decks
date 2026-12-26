# Where we are

**Now: chapter 3, The music library.** Updated 2026-12-26.

## Next step

The owner [tries a playlist](chapters/03-the-music-library/README.md#try-a-playlist) with familiar tracks in the [new Mac app](mac/README.md#try-it).

## Waiting for the owner

- On a CDJ, with a loop on: pull the first kick back with the wheel. Do you hear what is before the loop, or its end?
- How does the song list open on a player without a keyboard? A touch on the source tile, or a button of its own. Until then nobody can load a first song there.

## Last things done

- Chapter 2 passed the [30-minute Mac test](chapters/02-the-sound-engine/README.md#the-30-minute-test).
- **All finished programs are now in `main`.** A playlist goes the whole way in one version: made in the Mac app, exported, found on the player's screen, played. Everything below was tested with pretended hands, sticks, sound cards and songs. The full playlist test still needs real music. This version never ran on a real Raspberry Pi, a real button board or a real stick.
- [The Mac app](mac/README.md) has its [new window](mac/window/README.md): two decks on top, the music below, and a sidebar over the full height. Playlists, the copy to a stick, the mixer and the effects are in it, and it [asks nobody to check beats](DECISIONS.md#decided). A lost sound output stays silent until you choose one ([what it can't see](mac/README.md#when-an-output-changes)). It ran on Macs of GitHub only. The owner hasn't tried this version yet.
- [The screen of the player](screen/README.md), ahead of chapter 4: the approved design with the engine behind it. [The button board](board/README.md) and its program, ahead of chapters 6 and 7, [drive that screen](screen/README.md#with-the-button-board). A raw track now gets its beats [also when the finder isn't sure](screen/SPEC.md#loading-and-what-is-on-the-deck). A second program, [`wheel-check`](screen/wheel/README.md), waits for the first real wheel.
- [The first start of a Raspberry Pi 5](engine/pi/README.md), ahead of chapter 5, and a deck that [starts by itself](engine/pi/startup/README.md).
- [`deck-play`](engine/play/README.md), the player without a window. It [reads the stick of the Mac library](engine/play/README.md#a-stick-from-the-mac), starts a song [after its first second](engine/play/README.md#how-soon-a-song-can-play), and can [look for beats while it plays](engine/play/README.md#a-track-that-nobody-prepared).
- [The music library](library/README.md), with [whole nights](library/endurance/README.md#what-was-measured) of play while a stick was pulled out: every song in memory played on, and no correction was lost.
- [The sound of the mixer](mixer/SPEC.md), ahead of chapter 9, and [its two live inputs](mixer/live/README.md): one player can stop and come back while the other plays on.
- Two trials ahead of chapter 11, on one computer. [Two players and the mixer as three programs](three/README.md): while one player crashes and comes back, the other one loses nothing. And [one stick for both players](link/README.md). Nothing is decided, and the two hours of chapter 11 are still to be played.
- The key finder stays as it is, right on 408 of 604 pieces. [A new version](research/library/notes/02-key.md) was not better, and [a second opinion from a small model](research/key-second-opinion/README.md) gained 1.3 points, which can be chance.
- Step 6 of the engine: 40% less time for an average block, and the same sound in every bit. [What we measured](chapters/02-the-sound-engine/README.md#step-6-faster-and-lighter).
- The [beat finder](engine/notes/06-beat-finder.md) is more accurate: wrong and "sure" on 7 of 720 hard made-up tracks (38 before).
- The owner tried and [accepted](DECISIONS.md#decided) steps 3, 4 and 5 of [the engine plan](engine/SPEC.md) on 2026-12-24. [What each step built and measured](chapters/02-the-sound-engine/README.md).

## What exists

The sound engine, its test bench, a test window for the Mac and a player without a window, all in `engine/`. The music library in `library/`, the Mac app in `mac/`, the sound of the mixer in `mixer/`, the player's screen in `screen/`, the button board in `board/`, and two trials with two players in `three/` and `link/`. No wheel yet, and no parts bought. Buying starts in chapter 5.
