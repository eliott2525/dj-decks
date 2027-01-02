# Building the sound of the mixer

**Two tracks go in. Out come the sound for the room and the sound for the headphones. You hear the next track in the headphones, and it never leaks into the room.**

This is the plan for [chapter 9](../ROADMAP.md), started early, as software without a window. It says what each control does, exactly, and how we test it. [Chapter 1](../chapters/01-what-the-deck-does/README.md) has the list of controls. The rules for code that makes sound are the ones of [the engine](../engine/SPEC.md#rules-for-the-code-that-makes-sound).

What is marked **ours** below is our own choice, because no maker publishes it. The owner decides by ear.

> **Two-channel prototype.** The [default mixer layout](../chapters/01-what-the-deck-does/README.md#on-the-mixer) follows the [channel decision](../DECISIONS.md#mixer-layout), [EQ and Send](../DECISIONS.md#mixer-eq) and [echo tempo](../DECISIONS.md#mixer-tempo). The channel count, EQ, effects controls and manual tempo options below describe the current prototype.

## The way of the sound

The order matters more than any single control. It decides who can hear what.

![Each player goes through gain, EQ and filter. Then the way splits: over Cue to the headphones, and over the slider to the room](way.svg)

1. The Cue button takes the sound after the EQ and the filter, and **before** the slider. So you hear a track that the room can't, and you hear your EQ on it.
2. The effects take the sound **after** the slider. A closed slider sends nothing into them.
3. The headphones take the room mix **before** the main volume. So you can practise with the room turned down.
4. Nothing goes from the headphones side to the room side. No line in the drawing leads there, and no line in the code.

This is the order of the DJM-900NXS2 and the DJM-A9 ([A9 manual, p. 93](https://cdn01.4wall.com/cms/rentals/files/f6835eb526b3d2.pdf), [900NXS2 manual, p. 25](https://images.static-thomann.de/pics/atg/atgdata/document/manual/380319de.pdf)).

## Which mixer we follow

**The DJM, as in most clubs, with two repairs from others.** The owner played on CDJs, and a DJM is the mixer that usually stands next to them. We don't know which mixer they had.

| | DJM-900NXS2, DJM-A9 | Xone:96 | Model 1 | Ours |
|---|---|---|---|---|
| Gain | off to +9 dB | off to +10 dB | off to +10 dB | off to +9 dB, 0 in the middle |
| EQ | 3 knobs: off or -26 dB, to +6 dB | 4 knobs. The outer two: off to +6 dB, 180 Hz and 3 kHz | no bass and treble knobs: a filter at each end, and one wide bell | 3 knobs, off to +6 dB. A setting makes it -26 dB |
| EQ, slope | not published | not published. Its digital sister, the DB4: 24 dB per octave | about 12 dB per octave | 24 dB per octave |
| Filter | one knob for each channel: left takes the treble, right the bass | one large filter with three buttons, about 12 dB per octave | a large one for the whole mix | one knob for each channel, 12 dB per octave |
| Cue | before the slider, after the EQ | before the slider, before or after the EQ | before the slider, after the filters | before the slider, after EQ and filter |
| Echo and reverb | after the slider: the tail stays when you close it, and Cue doesn't have it | outside, by cable | outside, by cable | after the slider |
| Limiter for the room | yes, on when it leaves the factory | none mentioned | none mentioned | yes, always on |
| No Cue button pressed | silence | not published. On the Xone:92 you hear the room | not published | silence |

Sources: DJM: [A9 manual](https://cdn01.4wall.com/cms/rentals/files/f6835eb526b3d2.pdf) p. 24, 41, 56, 76, 90, 93, and [900NXS2 panel and data](https://waregem.be/media/51060/download) p. 6 and 12. Xone: [96 manual](https://vintageking.com/cdn/shop/files/allen-heath-xone-96-manual.pdf) p. 8 to 17, [92 manual](https://www.allen-heath.com/content/uploads/2026/07/Xone92-Limited-Edition-UG-iss_2.pdf) p. 14 and 22, [DB4 manual](https://r2.gear4music.com/media/29/292502/download_292502.pdf) p. 16 and 20. Model 1: [manual](https://www.adorama.com/col/productManuals/PLDAHMODEL1.pdf) p. 3 to 8 and 16, and [the graphs of the Model 1.4](https://images.equipboard.com/uploads/item/manual/112638/playdifferently-model-1-4-mixer-manual.pdf) p. 6. The DJM's "silence without Cue" is what its drawing shows, not a sentence in the manual.

**What we do differently, on purpose:**

- **Knobs in the middle change no bit.** No maker says what its EQ does in the middle. Ours does nothing there, and a test proves it.
- **The filter lifts less when the bass is what it lifts.** The Model 1 does this to protect the speakers. Ours lets the lift grow with the way of the knob. So a small turn to the right hardly makes the deep bass louder: at most 0.8 dB at a fifth of the way and 2.3 dB at a quarter, with the normal setting.

## The controls

The numbers are what the program takes. How a real knob or slider becomes such a number is in ["The hands"](#the-hands).

| Control | How many | Range | A new mixer starts at |
|---|---|---|---|
| Gain, Low, Mid, High, Filter | one for each channel | -1 to 1, 0 is the middle | 0 |
| Slider | one for each channel | 0 to 1 | 0 |
| Cue, Echo, Reverb: buttons | one for each channel | off, on | off |
| Blend | 1 | 0 is the cued tracks, 1 is the room | 0 |
| Headphones volume, main volume | 1 | 0 to 1 | 0 |
| Echo amount, reverb amount | 1 | 0 to 1 | 0 |
| Echo time | 1 | 1/16 to 4 beats | 1/2 |
| Reverb length | 1 | 0 to 1 | 1/2 |
| Tempo of the music | 1 | 40 to 250 BPM | 120 |
| Setting: lift of the filter | 1 | 0 to 1 | 0.4 |
| Setting: EQ kills at the left end | 1 | off, on | on |

There is no crossfader and no sync, [as decided](../DECISIONS.md#decided).

### Exact rules: every control

1. **Range.** A number outside the range counts as the nearest one inside. Something that isn't a number is ignored, and the control stays where it was.
2. **The middle and the ends.** For a knob with a middle, everything within 0.02 of the middle is exactly the middle. The last 0.01 at each end of a knob or a slider is exactly the end. A hand can't aim better, and a worn slider that shakes at the bottom would leak. In between, the way is spread evenly. (ours)
3. **Steps.** The mixer looks at its controls once per step: every 16 frames up to 48 kHz, 32 up to 96 kHz, 64 above. That is about a third of a millisecond. Steps are counted from the first frame ever made, so the size of a block never changes the sound.
4. **Moments.** A move carries the frame from which it counts. It takes effect at the first step that starts at that frame or later. A move that comes too late counts from the next step. Moves act in the order in which they were sent. No move waits for more than one second, because one with a wrong moment would stop all later ones.
5. **Following the hand.** A control runs after the hand through three equal followers of 1.5 ms. After a sudden move, half of the way is done in 4 ms, and 99% in 13 ms. After 30 ms a slider or a button is exactly where the hand is, in every bit. A knob that goes from one end to the other needs half a millisecond more. The three EQ knobs need 15 ms more, because short followers also sit behind their calculation. Between two steps every volume goes in a curve without a corner. (ours: a published time for DJ mixers was not found. The browser Chrome once used 4.5 ms for its volume, [says its maker](https://lists.w3.org/Archives/Public/public-audio/2013OctDec/0321.html))
6. **Buttons** follow the same way, so a Cue button never clicks. The echo time and the tempo don't: the echo has its own way to change (rule 65).
7. **The queue** holds 256 moves. One more is given back to the sender, who tries again. Nothing is lost silently.

### Exact rules: the way through a channel

10. **Input.** What isn't a number, or is infinite, becomes 0. Numbers over 8.0 (+18 dB) are limited to it. Numbers below -400 dB become 0. An input that is too short is silent for the rest, and the missing frames are counted.
11. **Gain.** 0 dB in the middle, off at the left end, +9 dB at the right end. To the right, each part of the way adds the same number of dB. To the left, halfway is -13 dB.
12. **Slider.** The volume is the square of the place: 0 dB at the top, -12 dB halfway, -40 dB at a tenth, and exactly off at the bottom. (ours. The Xone:96 has three curves, with about -22, -14 and -8 dB halfway)

### Exact rules: the EQ

20. Three knobs: bass below 200 Hz, treble above 2,500 Hz, middle in between. (ours. The makers don't publish these places. The Xone:96 names 180 Hz and 3 kHz)
21. **All three in the middle:** the sound is unchanged, in every bit, with no delay.
22. **One knob.** Right end: +6 dB for its part. Halfway to the left: -12 dB. Left end: its part is off, with 24 dB per octave from its edge. At the edge itself it is then -3 dB. Next to a part that is halfway down itself, a knob is at most half a dB from its number.
23. **All three at the same place:** the whole sound gets that volume, and nothing else changes. All three at the left end: exact silence.
24. **Two knobs at the left end:** only the third part is left, with the same slopes, and nothing sticks out at the edges.
25. **Never louder than asked.** At no frequency is the EQ louder than its loudest knob.
26. **With the setting off,** the left end is -26 dB in place of off, as on a DJM in its EQ position.
27. **How far off is off.** In its own part, more than one octave from the edges, a killed bass or treble is at least 24 dB down after one octave, 48 after two, 72 after three. A killed middle is at least 50 dB down at 700 to 1,000 Hz, and 18 dB or more from 300 to 1,650 Hz.

It is one filter whose memory never depends on the knobs. Only the way its results are added up does. So a fast turn can't make it ring, and there is nothing to switch on or off when a knob passes the middle.

### Exact rules: the filter

30. **Middle:** the sound is unchanged, in every bit.
31. **To the left:** takes the treble away. Its edge goes from 20,000 Hz down to 80 Hz. **To the right:** takes the bass away. Its edge goes from 20 Hz up to 10,000 Hz. Each part of the way moves the edge by the same number of octaves. (ours)
32. **Slope:** 12 dB per octave.
33. **The start.** In the first 8% of the way the edge stands still, at the end of what we hear, and the filter fades in. That is why nothing jumps when the knob leaves the middle.
34. **Lift.** The sounds at the edge get louder: by 3 dB with the normal setting, from -3 dB (none) to +12 dB. The lift is not there at the start and is complete at 30% of the way.
35. A filter knob that goes from one end to the other passes through the middle. An edge that runs through nine octaves in a twentieth of a second makes some sound above 3 kHz in any filter. Ours makes at most 3 dB more than a perfect filter with the same hand, or stays below -80 dB.

### Exact rules: headphones

40. **Cue** puts a channel in the headphones. Two Cue buttons: both channels, added.
41. **Blend.** At 0 you hear only the cued channels, and exactly nothing of the room. At 1 you hear only the room, and exactly nothing of the cued channels. In between, both follow a quarter circle: in the middle both are at -3 dB. (ours. Mixxx takes a straight line, with -6 dB for both in the middle)
42. With no Cue button pressed and the blend at 0, the headphones are silent.
43. The echo and the reverb are in the room mix. So you hear them in the headphones through the blend, and not through Cue.
44. **Volume.** The square of the place, as the slider. At the top, 0 dB.

### Exact rules: the room

50. **Main volume.** The square of the place. At the top, 0 dB: it never makes a track louder than it came in.
51. **Headroom.** One track at full volume leaves the mixer at half of what the converter can play (-6 dB). Two of them, one on top of the other, reach full volume together, and the limiter takes 1 dB away. The same for the headphones. (ours. A DJM keeps about 19 to 21 dB for this. The part that turns numbers into a voltage must make up for it, in chapter 10)
52. **Exact.** With one slider at the top, the other closed, the main volume at the top, everything else in the middle and no effect: the room gets the track, times one half, in every bit, 1.5 ms later.

### Exact rules: echo and reverb

60. **Buttons.** The program takes one switch for the echo and one for the reverb on each channel. How a hand works them is a question of the panel. The listening page does it as the DJM-A9 ([manual, p. 50](https://cdn01.4wall.com/cms/rentals/files/f6835eb526b3d2.pdf)): choose the effect and the channel, set the beat, the time and the level while it is off, then press one lit ON/OFF button. On: what comes out of the slider also goes into the effect. Off: nothing new goes in, and what is inside rings out.
61. **Amount.** From 0 to the middle, the effect is added and the track stays as it is. From the middle to 1, the effect stays and the track itself goes away, for the channels whose button is on. Each half follows the curve of the slider. At 0 the effect adds exactly nothing. When both effects are beyond the middle on one channel, both turn the track down. (this is how the staff of the maker describes the DJM's echo: [forum](https://forums.pioneerdj.com/hc/en-us/community/posts/206037603-DJM900-NXS2-Echo-Decay-Issue-Video-explanation))
62. **Time of the echo.** The number of beats times 60, divided by the tempo. When that is over 4 seconds, half of it, until it fits.
63. **The first echo** comes exactly after that time, to the nearest frame, as loud as the track when the amount is in the middle. Counted at the first frame that isn't 0.
64. **Each next echo** is 4.4 dB quieter (times 0.6) and has less bass and less treble. The bass is cut by 12 dB per octave below 200 Hz from the first echo on, so that two kicks don't add up. The treble loses 3 dB each time, from about 5 kHz. In between, from 950 to 1,300 Hz, only the 4.4 dB count. (ours. Mixxx: 3 dB for each echo. The Model 1 cuts its returns at 320 Hz)
65. **When the time changes,** the echo blends from the old place to the new one, in 20 ms. It doesn't glide, so the pitch never moves. Each moment in its memory is read only once, apart from the 20 ms of a blend. So when the time gets longer by more than that, the echo pauses for as long as the time has grown, and then goes on where it stopped. Sound that has died away never comes back. A time that keeps moving starts at most one blend every 100 ms, and only when it is 2 ms away. A smaller change counts after half a second of rest.
66. **The reverb** has no beat. It starts after about 5 ms, is dense, and dies away evenly. Its length is the time until it is 60 dB quieter: from 0.4 s to 8 s, and 1.8 s in the middle. High notes die sooner: at 8 kHz in a bit more than half the time. Below 250 Hz and above 12 kHz less and less goes in, by 12 dB per octave. A steady noise over all frequencies comes back about as loud as it went in, at every length. The left and right side differ. (ours)
67. **It always ends.** Neither effect can get louder by itself, at any setting. After the last sound went in, the output becomes exactly 0 in a limited time: the longest reverb in 40 s, and the echo of a track at full volume after 32 to 34 echoes. That is 8.5 s for echoes of a quarter of a second, and about 130 s for the longest ones of 4 s. A louder track needs one more echo for each 4.4 dB.

### Exact rules: too loud

70. **Limiter.** No number leaves the mixer above 0.89 of full volume (-1 dB). It is one limiter for the room and one for the headphones, and they don't know each other.
71. **Below that, it changes no bit.** It only makes the sound 1.5 ms late, all the time.
72. **Above that,** it sees the peak 1.5 ms before it comes, and turns the volume down in a smooth curve. The left and the right side get the same volume, so nothing moves sideways.
73. It always holds the lowest volume that any peak of the last 30 ms needs. Then it comes back: 63% of the way in 150 ms. So a steady note above 35 Hz keeps one volume, also when its peaks aren't equal, and when only one side of its wave is too loud. After the loudest possible sound, the volume is exactly 1 again within 2.5 s. (ours. Ableton's limiter offers 1.5, 3 and 6 ms, [and says that shorter ones distort more](https://www.ableton.com/en/manual/live-audio-effect-reference/))
74. **Inside** the mixer there is room for sounds far above full volume. A channel with +9 dB of gain and +6 dB of EQ is not damaged, and the main volume can bring it back.
75. **Why the ceiling is 1 dB lower than full:** the wave between two numbers can be higher than both. European broadcasters keep the same distance ([EBU R 128](https://tech.ebu.ch/docs/r/r128v5_0.pdf), p. 4). It isn't enough for every sound: between the numbers of a noise that the limiter holds, we measured up to 4.7 dB more.

### Exact rules: the lights

80. The light of a channel shows its sound after EQ and filter, before the slider. So you can set the gain while the room hears nothing.
81. The light of the room shows the sound after the main volume and before the limiter. A second light says how much the limiter takes away.
82. 0 dB is the loudest peak of one track with everything in the middle. The limiter starts at +5 dB.
83. A light goes up at once and falls by 20 dB in 1.7 s. It goes out completely at -120 dB.

### Exact rules: the outputs of the sound card

The mixer makes two sounds, one for the room and one for the headphones. These rules say on which outputs of a sound card they go. All of them are a proposal: the owner hasn't decided them.

90. **Four outputs or more.** 1 and 2 are the room, always. 3 and 4 are the headphones, or silent. The headphones mix can't be sent to 1 and 2, whatever the program asks for. The others are silent.
91. **Fewer than four.** Everybody who is connected hears the same thing, so there is one choice for all: the room, the headphones mix, or the split with the headphones mix on the left and the room on the right. It starts with the room.
92. **A closed way adds nothing.** Not one bit of the headphones mix is in the room, also when it holds numbers that aren't numbers.
93. **A switch** takes 10 ms, and so does the start. The sound of a card that was just opened rises from silence.
94. **After a change** the program can close all ways at once, without a fall. What comes next has only what it is asked for then.
95. **Something that doesn't fit** the number of outputs becomes the room alone, from the first number on. A card that suddenly asks for fewer outputs never gets the headphones mix on 1 and 2.

These rules end at the numbers that go to the card. Which socket plays which number, and what is plugged into it, only a listening test with the real card can show.

What a program does when a card is lost is not the job of the mixer. [What the Mac app does](../mac/README.md#when-an-output-changes).

## What a leak is, and what isn't

**The rule: the room never gets a sound that came into a channel while its slider was closed.**

An effect has a memory, so this needs exact words. Say that channel B was open, its echo was on, and you close the slider. Two different things can now be in the room:

- **The tail.** Sound of B that went through the slider **while it was open**, and comes back from the echo or the reverb a little later. The room already heard this sound. It is allowed, it only gets quieter, and it ends (rule 67), also when somebody moves the time of the echo meanwhile.
- **A leak.** Anything of B that came in **after** the slider had closed. It is never allowed, in any amount.

A meter can't tell them apart. So the test doesn't ask how loud it is. It asks where it comes from:

1. **Twin test for the room.** Run the mixer twice, with the same moves. From the moment that the slider of B is closed (30 ms after the move, when the volume is exactly 0), B gets a loud sound in one run and silence, or another sound, or numbers that aren't numbers, in the other. **Every bit of the room must be the same in both runs.** The tail is in both, so it cancels out. If a single bit differs, something new has leaked. The runs are compared until the slider opens again. Some of them last longer than the longest echo, because a leak could go through the echo and come late.
2. **Twin test for the headphones side.** Run it twice, with other places and moves of Cue, blend and headphones volume in the second run. Every bit of the room must be the same.
3. **Silent test.** With both sliders closed since the start, the room is exactly 0 in every number, whatever comes in and whatever the other controls do.
4. **The other way round.** With the blend at 0, the headphones get exactly the cued channels. A twin test shows that the channel that isn't cued changes no bit of them.

All four run with every other control at both ends, in the middle, at chosen places and at random ones, and while they move. They also run with a fault put in on purpose, to prove that they can fail: a tap after the wrong point, a leak of -120 dB, and a leak that comes 3.9 s late.

When a slider opens again, the EQ and the filter of the channel still ring from what came in just before, for some thousandths of a second. That isn't a leak: the channel is open.

There is one thing that this can't show: sound that gets from one wire to another in a real box. Chapter 10 measures that.

## The beat and the echo

The mixer gets sound and no tracks, so it doesn't know the tempo. It takes a number, `Tempo`, and doesn't ask where it comes from. For the echo the speed is enough: an echo repeats what went in, so it needs no first beat. **Where the number comes from is open:**

| Way | What it gives | Good | Bad |
|---|---|---|---|
| From the player, by a cable for data | The exact tempo, also while the tempo slider moves, and which player is loud | Always right for our own players | One more cable, or one that carries both. It must keep working when a player is gone |
| Tap a button to the music | The tempo, about right | Works with any source | One more button, and a hand |
| Listen to the sound | A guess, after some seconds | No cable, any source. DJMs do this when no player tells them | Can be half, double or wrong |

[Pro DJ Link](https://djl-analysis.deepsymmetry.org/djl-analysis/beats.html) works in the first way: one message for each beat, over a network cable, with the tempo in it. [Ableton Link](https://github.com/Ableton/link) is under the GPL or a paid licence, so we can't use its code in this project as it is. Our advice: the player sends its tempo with the sound, and a tap button is there for guests. It is decided in chapter 10, with the cables.

A second open question goes with it: each player has its own clock, and the mixer has a third one. After a minute they are some frames apart. With analogue cables this solves itself. With digital ones, the input must adapt. The mix itself takes frames at its own rate, so [the part in front of it](#live-sounds) does that. Which cables it will be is decided in chapter 10.

## Live sounds

On a table, the two sounds don't come out of files. They come from two players that start late, stop and come back. `live` is the part between them and the mix. It works for both kinds of cables, because chapter 10 hasn't chosen yet. All of these rules are a proposal, and all of them were tested with pretend players and a pretend card only. For rules 105, 109, 114 and 116 to 118, [the players were the real program](../three/README.md), with a pretend card.

A **piece** is what a player sends in one go. A **block** is what the mixer's card asks for in one go.

100. **The numbers.** Player A comes in on inputs 1 and 2, player B on 3 and 4. The room goes out on 1 and 2, the headphones on 3 and 4. Left is always the first one.

### Exact rules: a player with a clock of its own

It comes over a network, from another card or from another program.

101. **The reserve.** Some of its sound waits before it is played: one piece, one block, 24 frames for rule 104, 2 ms for the fade of rule 106, and 1 ms for a piece that comes late. With 128 and 128 that is 424 frames, 8.8 ms. When the card asks for a longer block than somebody promised, the reserve grows once, with one short gap.
102. **The clock.** The mixer reads a player up to 1 part in 1,000 faster or slower, so that the reserve stays as full as it should be. That is less than 2 hundredths of a semitone. With clocks that differ by up to 300 millionths, the reserve never runs empty. After the card stood still for some milliseconds, no player gets quieter later on.
103. **The delay is the reserve and the limiter** (rule 70), and it is the same after each return. When late pieces come one after the other, it may be up to 3 ms too long for about 2 seconds.
104. **Between two frames** the wave is calculated from the 48 frames around the place. The error is below -95 dB up to 10 kHz, and below -90 dB at 18 kHz.

### Exact rules: a player goes and comes back

105. **The mixer waits for nobody.** Whatever one player does, the other one keeps every bit on its way to its channel, and in headphones that play only that one. In the room both share one limiter (rule 70), as on every mixer. While it holds the sound back, a player that goes also lets the other one come up again.
106. **A player with a connection of its own fades out** in the last 2 ms that it sent. When it comes back, its reserve fills first, and then it rises in 10 ms.
107. **A piece that comes too late** is a short gap with the same fade. Afterwards the delay is again what it was (rule 103).
108. **Two connections never mix.** When a player starts again at once, the old sound ends before the new one begins.
109. **After 100 ms without a piece** the player counts as stopped, also when nobody said so. Until then the program only speaks of a gap. A player that sends at another rate is refused, and the program names both rates.

### Exact rules: the card of the mixer

110. **Four levels,** one for each input. They show what goes into the mix, and fall as rule 83 says. Numbers at full volume are counted. For a player on the card's own inputs they mean that the card has probably cut the wave.
111. **A factor for each input,** from 0 to 4, makes left and right equal. At 1 it changes no bit.
112. **A player on an input of this card has the clock of the card.** Nothing is corrected and nothing waits. But the card can't tell a pulled cable from a pause: both are silence. After 5 s below -60 dB, the program says which inputs are silent, one or both, and names the possible reasons. A cable that comes out is a hard cut, and nothing can fade it.
113. **The card itself goes.** Then nothing can come in or out. The program says that the card is gone, and not that the players are. It shows no levels. Without a word from the driver, it notices after 200 ms. It counts how often that happened. A card that runs and brings nothing in is something else, and has its own sentence.
114. **The card is back.** For 40 ms its outputs stay closed. In that time every control gets to where the hand has put it meanwhile. Then the sound rises. No old piece of a player comes out. An echo or a reverb that was ringing goes on where it was. Whether that needs a press is a question for the program around it.
115. **Too few inputs or outputs.** What is missing is silent, and nothing takes its place. With fewer than four outputs there are no headphones.
116. **Closed is closed.** With both sliders closed and no Cue, all outputs are exactly 0, whatever the players and the card do.

### Exact rules: the mixer as a program of its own

117. **Nothing is heard before the hands are known.** After its start, all outputs are exactly 0 until the controls have said where they are. After the program stood still for more than 100 ms, they are 0 again, and the program asks the controls once more. An answer to an older question doesn't count. Then rule 114 follows. Without this, a slider that was closed during a short standstill would still be open for the first blocks. The answer has to name each control that a hand has ever moved. One that it leaves out stays where the mixer last had it: at the start, both sliders and all volumes are at 0. When somebody else takes over the controls, only the newest one counts.
118. **A player is let in again without a question,** as often as it comes, and the other one notices nothing (rule 105). An input has one connection at a time.

**What no program can know:** which socket plays which number, and how the switches and knobs on a sound card stand. A wrong one can send the next track into the room, past the mixer, and every number in here is still right. Only a test tone and an ear find that. [The list](live/README.md#what-the-program-cant-know).

## The hands

A [small board](../board/MIXER.md) reads the knobs, the sliders and the buttons, and says where they stand. `panel` turns that into numbers for the controls, and what the mixer does into lights. All of these rules are a proposal. They were tested with calculated hands and calculated places only: no real knob has been measured.

### Exact rules: from a knob to a number

120. **The place.** The board says a place from 0 to 4,095. A knob with a click in the middle has three marks: its left end, its click and its right end. The others have two. Between two marks the way is spread evenly, and beyond the ends it is the end. The curves come later, in rules 11, 12, 22 and 31.
121. **The marks of a real knob** stand in a text file, one line for each knob: `HighA 221 2145 4030`. A mistake in it is named with its line, and then none of it counts. They are made from places that were seen a few times at each end and in the click: the innermost place at an end and 20 more, and the middle of what the click gave. When the click is more than 60 places (1.5%) apart from one time to the next, there is no mark, because rule 2 couldn't hold it.
122. **Without a file** every knob counts as perfect, with one exception: both sliders, the main volume and the headphones volume are closed below 205, 5% of the way. The data sheets of [Bourns' slider](https://www.bourns.com/docs/Product-Datasheets/PTA.pdf) and [knob](https://www.bourns.com/docs/Product-Datasheets/PTV09.pdf) allow 500 ohms or 1% at the end. Read as 500 ohms, a knob of 8,000 ohms ends at 4.9% of the way, and a closed slider would still play at -56 dB (calculated). No data sheet says how far the click is from the middle. The 2% of rule 2 may be enough or not. So each of the ten has to be measured once.

### Exact rules: how fast a control moves

123. **The fastest move.** From end to end, a slider needs at least 10 ms and every knob 50 ms, whatever the board says and however late it says it. A slider at 10 ms doesn't hold back a hand that cuts a track. 50 ms is the hand with which [clicks](#how-we-measure) are measured, and nobody turns a knob faster. It matters when a hand is told late: a Gain that was closed while the cable was out for 14 ms made a click of -75.9 dB when it went down in 10 ms and High was up. The long evenings found that. More than 5 ms at once don't count, so a program that stood still goes on without a jump. And no control moves before all messages that waited have been read. The outputs stay open during a stop of less than 100 ms, and the oldest message comes first. Before, a slider that a hand had opened and closed again during such a stop could jump to halfway (-12 dB) for one block, although the message that says "closed" was there already.
124. **The start.** Nothing is told to the mixer before every knob is known, and then everything is there at once. Nobody hears it, because of rule 117. A program that stood still does the same with `silent`. All buttons and the effect are off after a start, and the tempo is 120.
125. **The board is gone, or its converter is silent.** Everything stays as it was, and the music goes on. What a hand did just before still arrives. A button that was held is held no more. Cue, the effect, its time and the tempo live in the mixer, so they stay.
126. **It is back,** and the place of the hand is the truth. A gain, an EQ knob, a slider or a volume that stands lower than before goes there at once, as fast as rule 123 lets it. Everything else walks there evenly, from end to end in one second: what gets louder, the filter and Blend, because neither side of them is the quiet one, and `LEVEL/DEPTH`, because from its middle on less effect means more of the track. A difference of 1% of the way isn't walked. A hand that moves a walking knob moves the control by as much, and the rest of the walk goes on. A walking volume is never louder than the place of the hand, and at the end of the way both are the same.
127. **Gone again in the middle of a walk:** the walk stops where it is. A hand may have closed the slider meanwhile, and then nothing gets louder by itself. It goes on when the board is back.

**Why a walk.** On a DJM this can't happen: knobs and sound are in one box. Its manuals say nothing about it. DJ programs have the same problem with controllers. [Mixxx](https://manual.mixxx.org/2.3/en/chapters/advanced_topics) has a setting for it, Soft Takeover: the knob does nothing until it passes the old place. We tried three ways on paper:

| Way | Good | Bad |
|---|---|---|
| Jump at once | The hand is right at once | A track is suddenly at full volume, without a hand that did it |
| Wait until the hand passes the old place | Nothing changes by itself | A slider that was closed meanwhile goes on playing, and nobody sees why |
| Close at once, walk to everything else | A closed slider is closed, and what gets louder can be caught | For up to a second a knob and its sound disagree |

### Exact rules: the buttons and the effect

128. **Cue A and Cue B:** each press turns it round. The light is on while it is on. A press that is told twice counts once.
129. **The effect,** as on the [DJM-A9](https://cdn01.4wall.com/cms/rentals/files/f6835eb526b3d2.pdf) (p. 48 to 53): choose the effect and the channel, set the time and `LEVEL/DEPTH` while it is off, and press `ON/OFF`. The button blinks while the effect is on. A switch that is turned meanwhile takes effect at once, and what is inside the old effect rings out. The manuals of both DJMs don't say what happens then, so this is ours. Between two places of a switch, the last one counts.
130. **A place without an effect.** The switch has six places and there are two effects. Places 3 to 6 turn the effect off, and what is inside rings out. The light goes dark, and `ON/OFF`, `BEAT` and `TIME` do nothing. When the switch comes back to an effect, that is off until somebody presses the button. (ours: the light never says "on" for something that nobody can hear, and a switch alone never starts a sound)
131. **`BEAT` and `TIME`.** For the echo, `BEAT` goes through 1/16, 1/8, 1/4, 1/2, 3/4, 1, 2 and 4 beats. `TIME` moves it by 1 ms for each click, or by 10 when they follow each other within 40 ms, from 15 to 4,000 ms. A time beside the beats stays when the tempo changes, and `BEAT` leads back to the next one of the list. For the reverb, `BEAT` goes through 1, 10, 20 and so on up to 100%, and `TIME` moves it by 1%.
132. **`TAP`.** The third tap gives the tempo: the average of up to the last eight times between two taps, to a tenth. The echo then has 1 beat. The times are those of the finger, not of the reading. After 2 s without a tap it starts anew, and also after a time that is more than a quarter away from the average. Two times one after the other that are both more than 10% away, on the same side, are a new tempo. With `TAP` held, `TIME` moves the tempo by 1 and `BEAT` by 0.1.

**What differs from the DJM-A9** (manual, p. 47 to 53 and 81):

| | DJM-A9 | Ours | Why |
|---|---|---|---|
| Tempo at the start | It listens (`AUTO`) | 120, until somebody taps | [Not decided](#the-beat-and-the-echo) |
| Taps | "More than twice". No limit for a pause is published | The third one counts, a pause of 2 s | The numbers are ours |
| Beats of the echo | 1/16 to 16, also 1/3 and 2/3 | 1/16 to 4, without thirds | Our echo holds 4 s |
| `TIME` of the echo | 1 to 4,000 ms | 15 to 4,000 ms | The shortest time that our echo takes: 1/16 beat at 250 |
| Beat at the start | 1 | 1/2 | As on the listening page |
| `TIME` of the reverb | "Reverberation level", 1 to 100% | Its length, 0.4 to 8 s | Rule 66 |
| Which part of the sound gets the effect | Three buttons: low, mid, high | All of it | No such buttons |
| Channels | One, or the whole mix, a microphone or a side of the crossfader | A, B or both | There is nothing else |

The [listening page](listen/) has the same list of beats, the same `ON/OFF` and the same pause for `TAP`. It differs in four things, because it has a mouse and a screen: `TIME` is a knob with two ends, a tap doesn't set 1 beat, a tap that slips counts like the others, and `BEAT` is not there for the reverb.

### Exact rules: the lights

133. **Columns.** The two channels as in rule 80 and the room as in rule 81, in half decibels above -60 dB. The mixer has one number for the room, so left and right show the same.
134. **The limiter:** how many half decibels it takes away from the room (rule 81).
135. **The display:** the places of both switches, the place in the list of beats or nothing beside it, the tempo to a tenth, and the time in ms: from echo to echo, or until the reverb is 60 dB quieter.

### Exact rules: how it runs

136. **It can't be stopped by what it hears.** News in any order, twice, from the future or with impossible numbers never give a number outside the range of a control. It takes no memory while it runs, doesn't wait and has no clock, so it could also run in the callback of the card.
137. **Every 10 ms or more often** somebody has to give it the time. While something walks, every millisecond is better.
138. **Sentences.** It says once what happened: the board is there, gone, blind or sees again, and which knobs walk.

### Exact rules: the board and the program

These are for [`deck-mixer --knobs`](program/README.md). No DJM has them, because its knobs can't be unplugged. So they are ours, and an ear has to agree with 140.

139. **Only the board opens the mixer,** once it has said where its knobs stand. A script can't know that somebody closed a real slider, so its answer to the question of rule 117 counts only while no such board was ever there. The board has answered when its message was made after the program woke up. Up to 63 older ones come first, and they open nothing. Before the answer, every control goes to its knob at once, because nobody hears it.
140. **No board after a standstill.** The program waits 1 s for one that sees its knobs. Then the music goes on with the last places: those that the mixer has, also when a script gave them. When a cable is plugged in meanwhile, that board gets 1 s of its own, but after 3 s the music is back whatever the cable does. When the program stands still once more while it waits, it begins to wait again. A slider that was closed while nobody could see it is then heard. The other choice would be a room that stays silent until somebody finds the cable.
141. **A script and the knobs** may turn the same controls, and the last word counts. The program says when a script moved something away from its knob. There it stays until somebody moves that knob, also when the cable comes out and in again meanwhile. Then the control goes to the knob from where it is, as in rule 126, and never in one step: a knob that moves by a hair can be a whole way off. A press turns Cue round from where the script has put it. The effect's button and its switches go on from what they did last. When a script has opened the mixer and the first board comes later, nothing jumps: rule 126 holds from the places that the script gave. The echo and the reverb have one knob, and each walks there from its own number. Cue stays, an effect goes off, and the tempo is 120. After a standstill, every control is where its knob is, if a board sees the knobs. Without one, everything stays where the mixer has it, so a track that a script closed stays closed.
142. **No thread of the sound waits for the cable.** One thread reads the board and leaves numbers behind, and the card takes the newest ones for each block. The lights have a thread of their own, because Linux can let a write to a board that hangs wait for 5 s. When lights are still on their way, the next ones are left out.
143. **Of two boards** the one with the lower number in Linux counts. When it goes, the other one takes over like a cable that is in again (rule 126).

### What was measured

Calculated hands, from the converter to the card: the knob trembles by 3 places both ways, the board tells steps of 4, each message comes up to 1 ms late, the program looks at the panel every 10 ms and every millisecond while something is on its way, the card asks for 128 frames at 48,000. Notes of 50 and 100 Hz, both ways, measured as in ["Clicks"](#how-we-measure). The numbers are the loudest moments above 3 kHz, and the limit is -80 dB.

| | Worst number, without the filter | Filter, against its limit |
|---|---|---|
| Every knob, hands of 1, 10, 50, 300 and 2,000 ms from end to end | -84 dB (`LEVEL/DEPTH`), -89 dB (Gain), -91 dB (EQ), -94 dB (slider) | 4.3 dB below |
| A hand of 50 ms, with nothing for 10 ms in the middle | -87 dB (`LEVEL/DEPTH`) | 5.0 dB below |
| Nothing for 100 ms, then all of it at once | -88 dB (`LEVEL/DEPTH`) | 3.3 dB below |
| Blocks of 256 frames | -82 dB (`LEVEL/DEPTH`) | 6.3 dB below |
| Blocks of 480, 512 and 1,024 frames, hands of 1, 50 and 300 ms | -86 dB (slider and `LEVEL/DEPTH`, 1 ms), -89 dB (Gain) | 2.7 dB below |
| Fault on purpose: the same without the steps of a long block | **-75 dB** (Gain, 1 ms), **-79 dB** (`LEVEL/DEPTH`) | **8.4 dB above** |
| The board comes back, and one knob stands at its other end | -95 dB (slider), -98 dB (Gain), -99 dB (EQ) | -113 dB, far below |
| Gain goes from the middle to its end while the cable is out for 14 ms. High up, Blend in the middle, 50 Hz, blocks of 64, at 40 moments of the note | -92 dB | |
| A press or a turned switch, also while the echo or the reverb is on | -92 dB (the effect switch, when only the effect is heard) | |
| Fault on purpose: without rule 123, after a gap of 100 ms | -68 dB (`LEVEL/DEPTH`) | 11.6 dB above |
| Fault on purpose: the same with every knob as quick as a slider | **-77 dB** (Gain) | |

- **The steps of the board aren't heard.** With perfect places and a card that asks eight times as often, Gain, the bass and the filter change by less than 2 dB with a hand of 50 ms. The followers of rule 5 smooth both.
- **Long blocks.** The mixer reads its controls once in each block of the card, because a block is made in one go. In a block of more than 128 frames, Gain, the filter and the amount of an effect go to their new place in equal steps, one for each 128 frames. They arrive later by that: 8 ms with 512 frames, and 19 ms with 1,024, at 48,000 (calculated). All other controls are quiet enough without steps and go at once, so no slider closes later. Up to 128 frames, no bit changes. Behind the closed outputs of rule 114 everything goes at once.
- **The whole way,** from the news to the numbers for the card, with noise on both channels: silent before the hands are known. A gap of a second changes no bit. The twin tests of the room find no bit of a channel that was closed by the hand, while the cable was out or while the converter was silent, from 44 ms after the news on. That holds for a chosen case and for 40 random ones of 3 seconds with moving knobs, cables that come out, buttons and switches. Other hands on the headphones side change no bit of the room.
- **From a hand to the block that uses it:** 3.2 ms in the middle of 200 small moves, 4.3 ms in nine of ten and 5.2 ms at most. That was measured on a busy computer, with the real threads and the real rules of the board, a pair of sockets for the cable and blocks of 128 frames. Calculated it is up to 1.2 ms for the measurements of the board, 1 ms for USB and 2.7 ms for the block: 4.9 ms. The limiter and the sound card come on top.
- **The board and the program** (rules 139 to 143), with cables that come out and programs that are frozen at any moment. In 2,000 calculated evenings of 20 s, with 33,294 standstills, 33,667 cables that came out and 76,338 controls that a script turned, a slider that was closed meanwhile was never heard, and no control went faster than rule 123. One such evening found a real fault first: a program that stood still while it waited for its board opened too early. The real programs did the same as the calculated ones with a board that exists only in the kernel of Linux, frozen for 2 s. Twenty-four faults on purpose are found, among them an old message that opens a slider before the newest one is read, an old place that opens the mixer, a script that opens it although a board is there, a slider that keeps playing when it was closed without the cable, and a hand that waits for the lights. Four of them weren't at first, because the 40 ms of rule 114 hid them, or because the tests always came at the same moment between two messages. So a test now looks at where the slider is in the first block after the mixer opens. Someone who hadn't written it then found four more faults: without a board, a standstill undid what a script had done. A knob that moved by a hair took its control back from a script in one step. The reverb jumped to the echo's number when the first board came. And after a stop of 72 to 107 minutes the mixer stayed silent, because the clock of the board had gone round. All four are repaired, and each has a test.
- **Seven faults on purpose** in `panel` are all found: sliders that are open before anybody said so, no walk, a walk that also slows closing, a walk that goes on without the board, a panel that forgets its buttons with the cable, a press that counts twice, and the headphones volume on the room.

**The three curves of the DJM's slider.** Its manual names them without numbers: steep near the top, even, steep near the bottom (p. 26). The Xone:96 has about -22, -14 and -8 dB halfway, and rule 12 gives -12. A switch for this would need a second curve in `core`, because the panel's number goes through the square there, and one more setting on the panel. It isn't built.

## How it is built

A Rust workspace of its own, in `mixer/`. Nothing in `engine/` changes, and nothing here knows a track.

| Part | Job | Rule |
|---|---|---|
| `core` | The sound: two inputs, all controls, two outputs | Uses no other library. The five [rules for code that makes sound](../engine/SPEC.md#rules-for-the-code-that-makes-sound) count here too |
| `bench` | Measures `core` against this file, in blocks of any size | May use the engine's own measures, by path |
| `live` | [Two live players](#live-sounds) into `core`, and both of its sounds to one card. It opens no card itself | Never waits. One thread writes into a reserve, one reads. The same five rules |
| `program` | [`deck-mixer`](../three/README.md): `live` as a program of its own, with a socket for each player and one for the controls, or with [the real knobs](program/README.md). Its card is a pretend one | The thread of the card waits only for its clock. The others may wait |
| `panel` | [The hands](#the-hands): from what the board says to the numbers for the controls, and back to its lights | Opens no cable, has no thread and no clock. The same five rules |
| `card` | [`card-check`](card/README.md): is the real sound card connected right? It measures itself through two cables, with `live` in the way, before anybody listens | Nothing above -20 dB leaves it, and it opens no other card |
| `listen` | A web page to try it by ear, with the same `core` inside | A test bench for the ear. It says nothing about how the mixer will look |

- **The same bits everywhere.** `core` uses only plus, minus, times, divide and square root, which give the same result on every processor. So the page plays what the tests measured.
- **Inside,** numbers have 64 bits. The outputs have 32.
- **Rates** from 44,100 to 192,000. All memory is reserved when the mixer is made.
- **Time:** the same work for each block, whatever the controls do.

## How we measure

Test sounds are single notes, noise and single impulses. They are made to be measured, not listened to.

| We measure | How | Target |
|---|---|---|
| Unchanged in the middle | Noise through one channel, everything in the middle. The output against the input, bit for bit | Exactly the input times one half, 1.5 ms later (rule 52) |
| Leaks into the room | The twin tests and the silent test [above](#what-a-leak-is-and-what-isnt) | Not one bit |
| Leaks between headphones and room | The same, the other way round | Not one bit |
| Outputs of the card | Twins with other headphones, on cards with 1 to 16 outputs, from every choice to every other one. In `core`, not in the bench | Rules 90 to 95, in every bit |
| Curve of the EQ | An impulse for each place of the knobs, and its spectrum | Within 0.5 dB of the calculated curve of a digital filter at this rate, from 20 Hz to 20 kHz at 96 kHz and more, and up to 8 kHz at 44.1 and 48 kHz. Rules 22 to 27 |
| Curve of the filter | The same | Edge within 3% of rule 31, slope and lift within 0.5 dB |
| Clicks | Notes of 50 and 100 Hz at full volume, while one control jumps from end to end, and while a hand moves it. What appears above 3 kHz was made by the mixer. The engine's own measure. 0 dB is one track at full volume in the room, so what comes out is doubled first | Below -80 dB with one hand that needs at least 50 ms from end to end. Two controls at once can add up. The filter may be louder, but at most 3 dB louder than a perfect filter with the same hand. A jump in no time, which only a computer can do, is measured and shown |
| Added noise and distortion | A note of 1 kHz at full volume, with every knob at some place, below the limiter | Below -120 dB |
| Echo | One impulse. When and how loud each echo comes | The nearest frame. Within 0.1 dB in its own band |
| Reverb | One impulse. Time to -60 dB in each octave, how dense, how even, left against right | Within 10% of the asked length at 500 Hz to 2 kHz. Echo density 0.9 or more at 80 ms, and on average from there on ([Abel and Huang](https://arxiv.org/pdf/2404.00082), p. 8). The loudest single note of the late part stays below the rest of the notes around it |
| Limiter | Loud notes, noise and impulses up to +18 dB | Never above the ceiling. A steady note of 50 Hz that is 6 dB too loud, also with an overtone: distortion below -60 dB |
| Silence | Silence in, with everything at every place | Exactly 0 out. After a sound: exactly 0 in the time of rule 67 |
| Damaged input | Numbers that aren't numbers, infinite, enormous, tiny, for a while and then a normal sound | No bad number comes out. After 40 s, the output is the same as if it had never happened, to within -120 dB. After a silence, in every bit |
| What is there twice | The same moves and sounds with channel A and B changed over, and with left and right. Cue against the room. The controls of a silent channel | The same in every bit. Left and right without the reverb, whose sides differ on purpose |
| Block size | The same moves in blocks of 1, 64, 127, 256, 512 and changing | The same in every bit |
| Random hands | Thousands of scripts that move all controls, repeatable from a seed | All rules above, in each of them |
| Memory | Everything reserved, and that nothing is reserved while it plays | Below 20 MB. Nothing |
| Time | The slowest block of 64 and of 256 frames, everything on. The same sound plays five times, and each block counts with its best time, because other programs disturb other blocks each time. The slowest single block is shown too. Measured on one quiet machine, never on GitHub's | Below 10% of the time that the block lasts. On a Raspberry Pi: chapter 10 |
| Live sounds | Pretend players and a pretend card in calculated time, so an hour takes seconds. Each run is compared with one in which the player never came. In `live`, not in the bench | Rules 100 to 116 |
| Long evenings | Pretended hands on every knob, slider, button and switch, with noise in the voltages. The cable comes out for 1 ms to 10 s, the board starts again, a converter fails, messages are late or lost, the program or its card stands still. From the voltages over the real rules of the board, its messages, the panel and the gate of rule 117 to the four outputs, in blocks of 64, 128 and 256. Three runs side by side: the evening, the same with another sound in each closed channel, and the same with other hands on the headphones side. In [`program`](program/tests/long/main.rs) | The twin tests of the room: not one bit, from 30 ms after the mixer has the slider at 0. When the slider opens again, less than -400 dB may be left of the other sound in the EQ (rule 10). The mixer has the slider at 0 at most 60 ms after the hand, or after the first message when some in a row were lost, and 400 ms after the first message when the board was gone. Every control where the hand is, 1.5 s after a failure. No control moves faster than rule 123, and none walks faster than rule 126. No slider opens by an old message when a newer one that says "closed" has been read. That happened in 1 of about 120 evenings, and the twins showed it in 1 of 5,492. No button does anything without a finger. Clicks as above, one hand at a time and without the filter. But where Gain or Low make the channel louder than one track, the limit is 80 dB below the channel: at most 15 dB higher. What a control adds to a sound grows with that sound. The loudest click so far, -73.6 dB from echo to reverb with both at the right end, is -88.6 dB with both in the middle. Only time in which the runs were really compared counts, and there is a least amount of it |

A measure must be able to fail. For each row of the bench there is a mixer with a known fault, and the bench must catch it.

## What this doesn't decide

- How the mixer looks, and how many buttons share a job. That is the body, and chapter 10.
- Whether the owner likes these curves. The page is there for that.
- The converters, the cables, the hum. Chapter 10.
