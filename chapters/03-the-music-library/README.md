# The music library

**How does the player know where to put a loop as soon as you load a song?** The Mac finds the beats ahead of time. It saves their positions with the song on the USB stick. When you press Loop, the player already knows where the nearest beat is.

## Why the lines can drift

The **waveform** shows the sound over time. In this example, each tall shape starts with a kick drum. The vertical lines show where the player expects the beats. Together those lines are the **beat grid**.

![The grid starts on the kicks but runs ahead after three minutes.](grid.svg)

The track plays at 120 beats per minute (BPM). That puts the kicks half a second apart. If the Mac guesses 120.1 BPM, each gap between lines is about 0.4 milliseconds too short. After three minutes the lines are already 150 milliseconds early. A loop can land exactly on a line and still miss the kick.

## Try a playlist

1. In [Decks](../../mac/README.md#playlists-and-covers), add a folder of about ten tracks you know. Make a short playlist in an order you can remember.
2. Use [Test export](../../mac/README.md#test-export) to copy the playlist into a new folder. For this first test the folder takes the place of a USB stick.
3. Drop the exported folder onto [Deck Screen](../../screen/README.md). Press **B**, open **Playlist** and check the order. Choose a song with the arrow keys, press **Enter** to load it and **Space** to play.

## The decision and the test

We [prepare songs on the Mac](../../DECISIONS.md#decided). We still have to choose how the player will find beats for songs the Mac has never seen.

**Chapter 3 is finished when** you can quickly find any of your tracks on the stick and the beat grid lands on the kick.
