# The music library

**How does the player know where to put a loop as soon as you load a song?** The Mac finds the beats ahead of time. It saves their positions with the song on the USB stick. When you press Loop, the player already knows where the nearest beat is.

## Why the lines can drift

The **waveform** shows the sound over time. In this example, each tall shape starts with a kick drum. The vertical lines show where the player expects the beats. Together those lines are the **beat grid**.

![The grid starts on the kicks but runs ahead after three minutes.](grid.svg)

The track plays at 120 beats per minute (BPM). That puts the kicks half a second apart. If the Mac guesses 120.1 BPM, each gap between lines is about 0.4 milliseconds too short. After three minutes the lines are already 150 milliseconds early. A loop can land exactly on a line and still miss the kick.

## Try a playlist

Make a playlist of three familiar tracks in an order that is easy to recognise, for example C, A, B. Export just that playlist. On the Mac you can use a new folder for a rehearsal. On the Pi use a [prepared USB stick](../../engine/pi/startup/README.md#when-something-is-missing).

Open the export in [Deck Screen](../../screen/README.md). Check the order, find a track by name and play each song. On one track with a steady tempo, try a four-beat loop near the start and again near the end. Does the loop start on the kick both times? If it drifts, note the track and time.

## The decision and the test

We [prepare songs on the Mac](../../DECISIONS.md#decided). We still have to choose how the player will find beats for songs the Mac has never seen.

**The test:** find any of your tracks quickly on the stick and check that the beat grid lands on the kick.

The owner [confirmed the playlist check](../../DECISIONS.md#mac-acceptance) on the Mac on 26 December. The result did not specify a folder or a stick. Check the physical stick with the [first Pi player](../05-onto-the-raspberry-pi/README.md).
