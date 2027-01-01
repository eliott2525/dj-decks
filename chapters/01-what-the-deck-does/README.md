# What the deck does

**The deck has one job: play one track to the room while you prepare the next one in your headphones, then swap them without a gap.** That swap is called a transition. Do one here, and you'll use almost everything we have to build.

![Player A plays to the room. Player B is only in the headphones](transition.svg)

## What you just did

1. **You started B while the room heard only A.** B was playing, but its slider on the mixer was down.
2. **You listened to B in your headphones.** The headphones button takes the sound before the slider, so you hear a track the room can't.
3. **You matched the speeds.** Speed is counted in beats per minute (BPM). At 124 and 127 BPM, the kicks separate after a few seconds, whatever you do.
4. **You lined up the kicks.** Two tracks at the same speed can still hit at different moments. Turning the wheel moves B slightly forward or back.
5. **You swapped them.** B's slider went up, A's went down.

## Who does what

**A player** finds a track, plays it, and controls its speed and position. It can't tell who is listening.

**The mixer** decides who hears what. It receives sound and can't tell which track it is.

This is why we can build three separate boxes. If player B freezes, player A still plays and the mixer still sends it to the room. It is also why we can build and test one player long before the mixer exists.

## The list for version 1

We agreed on this list on 21 December 2026, and added five functions the day after. **Yes** means it is in version 1, because a transition needs it or because we chose it. **Later** means after version 1.

| On each player | What it does | Version 1 |
|---|---|---|
| Search and load | Find a track on the USB stick and get it ready | Yes |
| Back to the waveform | Leave the search in one move | Yes |
| Play | Start and pause | Yes |
| Cue | Jump back to a chosen starting point | Yes |
| Tempo slider | Change the speed | Yes |
| Wheel, to nudge | Move the track slightly to line up the kicks | Yes |
| Waveform, BPM and beat lines | See the kicks coming, the speed, and where each bar starts | Yes |
| Loop | Press once for the start, once for the end, and that part repeats | Yes |
| Quantize | Move the start and end of a loop onto the nearest beat, so it repeats cleanly | Yes |
| Automatic loop | One press loops a chosen number of beats | Yes |
| Halve or double a loop | Go from 4 beats to 2 to 1 while it plays, and back | Yes |
| Beat jump | Skip a few beats forwards or backwards and stay in time | Yes |
| Slip | The track goes on silently while you loop or scratch, and you land where it would have been | Yes |
| Fix the first beat | Correct the beat lines by hand when the analysis got them wrong | Yes |
| Key lock | Change the speed without changing the pitch | Yes |
| Wheel, to scratch | Move the sound by hand, like a record | Yes |
| Musical key | See which tracks go well together | Yes |
| Sync | Let the player match the speeds for you | Later |
| Hot cues | Jump to saved points in the track | Later |

## On the mixer

The [default design](../../DECISIONS.md#mixer-layout) has four stereo channels. The exercise above uses the two in the middle. The [software prototype](../../mixer/SPEC.md) still handles two channels.

| Control | What it does | Version 1 |
|---|---|---|
| Four vertical faders | Set each source’s volume in the room. Player A uses channel 2 and B uses 3 | Yes |
| LINE on channels 1 and 4 | Plug in a guest CDJ or another line-level source on either side | Yes |
| Gain | Match the incoming levels before mixing | Yes |
| Low, Low Mid, High Mid, High | Adjust the four frequency bands separately on each channel | Yes |
| Headphones button on each channel | Choose what you hear in private | Yes |
| Headphones blend and volume | Hear the next track over what the room hears | Yes |
| Main volume and level lights | Set the room volume and see if it's too loud | Yes |
| Filter | Fade a track by removing its bass or treble | Yes |
| SEND on each channel | Set how much of that source goes into the shared effect | Yes |
| Shared echo and reverb controls | Choose the effect and its settings. Echo tempo comes only from a player | Yes |
| Crossfader | Slide from one player to the other in one move | Later |

Leaving something out of version 1 doesn't rule it out for later. It keeps the first player small enough to finish.

## This chapter is finished

The test was to agree on a one-page list for version 1, and this is the list. Next, [chapter 2](../02-the-sound-engine/README.md) turns the player's half into a program that makes sound.
