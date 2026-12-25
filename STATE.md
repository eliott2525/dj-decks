# Where we are

**Now: chapter 2, The sound engine.** Updated 2026-12-25.

## Next step

The owner plays for 30 minutes with the Mac version `try-6a`. That test ends chapter 2. Then comes chapter 3, the music library. Meanwhile the [new look of the Mac app](DECISIONS.md#decided) gets built: two decks on top, the music below, and a sidebar over the full height.

## Waiting for the owner

- Play for 30 minutes. "late blocks" and "Mac overloads" in the window must both stay at 0.
- Try a playlist on the Mac: make it in the app, export it into a folder, and find and play it on the screen of the player.
- On a CDJ, with a loop on: pull the first kick back with the wheel. Do you hear what is before the loop, or its end?
- How does the song list open on a player without a keyboard? A touch on the source tile, or a button of its own. Until then nobody can load a first song there.

## Last things done

- **All finished programs are now in `main`.** A playlist goes the whole way in one version: made in the Mac app, exported, found on the player's screen, played. Everything below was tested with pretended hands, sticks, sound cards and songs. Nobody has heard this version yet, and it never ran on a real Raspberry Pi, a real button board or a real stick.
- [The Mac app](mac/README.md), ahead of chapter 3. New songs are ready first, and the AI model works [afterwards](mac/README.md#two-passes). It has [playlists and covers](mac/README.md#playlists-and-covers), a [large waveform that moves](mac/README.md#looking-listening-and-correcting), an [export into a folder](mac/README.md#test-export), and a trial with [two decks and the mixer](mac/README.md#mix). In Mix, a lost sound output now stays silent until you choose one, so the headphones mix doesn't move to the speakers by itself ([what it can't see](mac/README.md#when-an-output-changes)). In the song list, a drag on a waveform still moves the first beat, which the owner wants to stop.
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
