# Where we are

**Now: chapter 3, The music library.** Updated 2026-12-25.

## Next step

Finish the [new Mac app layout](DECISIONS.md#decided). Once it supports making and exporting playlists, [try a playlist](chapters/03-the-music-library/README.md#try-a-playlist) with familiar tracks.

## Waiting for the owner

- On a CDJ, with a loop on: pull the first kick back with the wheel. Do you hear what is before the loop, or its end?
- How does the song list open on a player without a keyboard? A touch on the source tile, or a button of its own. Until then nobody can load a first song there.

## Last things done

- Chapter 2 passed the [30-minute Mac test](chapters/02-the-sound-engine/README.md#the-30-minute-test).
- **All finished programs are now in `main`.** A playlist goes the whole way in one version: made in the Mac app, exported, found on the player's screen, played. Everything below was tested with pretended hands, sticks, sound cards and songs. The full playlist test still needs real music. This version never ran on a real Raspberry Pi, a real button board or a real stick.
- [The Mac app](mac/README.md) is getting its [new layout](DECISIONS.md#decided). New songs are ready first, and the AI model works [afterwards](mac/README.md#two-passes). It has [playlists and covers](mac/README.md#playlists-and-covers), a [large waveform that moves](mac/README.md#looking-listening-and-correcting), an [export into a folder](mac/README.md#test-export), and a trial with [two decks and the mixer](mac/README.md#mix). In Mix, a lost sound output now stays silent until you choose one, so the headphones mix doesn't move to the speakers by itself ([what it can't see](mac/README.md#when-an-output-changes)). In the song list, a drag on a waveform still moves the first beat, which the owner wants to stop.
- **The player was compared with the version 1 list and the manual of the CDJ-3000, and repaired.** On a paused track, the edge of the wheel [moves the track](screen/SPEC.md#the-button-board), so a cue point gets exactly on the kick. The screen [says why](screen/SPEC.md#when-something-goes-wrong) a song doesn't come. All players load songs [in the same way](engine/play/README.md#how-soon-a-song-can-play). Only tested with pretended hands, sticks and sound cards.
- Two things of version 1 are still missing on the player: opening the song list without a keyboard, and moving beat lines that lie beside the kick by less than a beat.
- [The screen of the player](screen/README.md), ahead of chapter 4: the approved design with the engine behind it. [The button board](board/README.md) and its program, ahead of chapters 6 and 7, [drive that screen](screen/README.md#with-the-button-board). A raw track now gets its beats [also when the finder isn't sure](screen/SPEC.md#loading-and-what-is-on-the-deck). A second program, [`wheel-check`](screen/wheel/README.md), waits for the first real wheel.
- [The first start of a Raspberry Pi 5](engine/pi/README.md), ahead of chapter 5, and a deck that [starts by itself](engine/pi/startup/README.md).
- [`deck-play`](engine/play/README.md), the player without a window. It [reads the stick of the Mac library](engine/play/README.md#a-stick-from-the-mac), starts a song [after its first second](engine/play/README.md#how-soon-a-song-can-play), and can [look for beats while it plays](engine/play/README.md#a-track-that-nobody-prepared).
- [The music library](library/README.md), with [whole nights](library/endurance/README.md#what-was-measured) of play while a stick was pulled out: every song in memory played on, and no correction was lost.
- [The sound of the mixer](mixer/SPEC.md), ahead of chapter 9, and [its two live inputs](mixer/live/README.md): one player can stop and come back while the other plays on.
- [The mixer's knobs](board/MIXER.md), ahead of chapters 9 and 10: the program for a second small board with 16 knobs and sliders, and [the way of a hand into the mixer](mixer/SPEC.md#the-hands). When the cable comes out, the music goes on, and nothing gets loud by itself when it is back. [`card-check`](mixer/card/README.md) finds out whether the mixer's sound card is connected right, before anybody listens. All of it was tested with pretended hands, boards and cards only.
- Two trials ahead of chapter 11, on one computer. [Two players and the mixer as three programs](three/README.md): in [whole sets of two hours](three/README.md#what-was-measured), one player, the mixer or its card failed again and again, and the other player lost nothing. And [one stick for both players](link/README.md). Nothing is decided, and [chapter 11 with real boxes](three/README.md#what-chapter-11-still-has-to-test) stays open.
- The key finder stays as it is, right on 408 of 604 pieces. [A new version](research/library/notes/02-key.md) was not better, and [a second opinion from a small model](research/key-second-opinion/README.md) gained 1.3 points, which can be chance.
- Step 6 of the engine: 40% less time for an average block, and the same sound in every bit. [What we measured](chapters/02-the-sound-engine/README.md#step-6-faster-and-lighter).
- The [beat finder](engine/notes/06-beat-finder.md) is more accurate: wrong and "sure" on 7 of 720 hard made-up tracks (38 before).
- The owner tried and [accepted](DECISIONS.md#decided) steps 3, 4 and 5 of [the engine plan](engine/SPEC.md) on 2026-12-24. [What each step built and measured](chapters/02-the-sound-engine/README.md).

## What exists

The sound engine, its test bench, a test window for the Mac and a player without a window, all in `engine/`. The music library in `library/`, the Mac app in `mac/`, the sound of the mixer in `mixer/`, the player's screen in `screen/`, the boards behind the buttons and the knobs in `board/`, and two trials with two players in `three/` and `link/`. No wheel yet, and no parts bought. Buying starts in chapter 5.
