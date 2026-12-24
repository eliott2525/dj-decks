# How others let you repair a track

Read on 24 December 2026, for the three designs Line, Ask and Tap. We didn't run any of these programs.

**Source** marks what a page says. **We conclude** marks what we make of it. How these programs store a library is in [another note](../../research/library/notes/01-existing-software.md).

Three words:

- **Bar:** a group of beats, four in most dance music. The **one** is its first beat. Other programs call it the downbeat.
- **Grid:** the lines that a program draws on the beats.
- **Anchor:** a point in a track where a new part of the grid starts. Some programs call it a marker.

## 1. What we take from it

1. **One action sets the one: "here".** djay 6 replaced it by arrows that move beat by beat, and users ask for the old way back. *Line* (pull), *Tap* (tap), *Ask* (choose).
2. **"Only from here on" stands next to "the whole track".** Say which one it is before the click. Never move the lines before that place, and never change the tempo to make a short bar fit. *All three.*
3. **A tap chooses the beat, not the millisecond.** People usually tap a little early. The app puts the line on the nearest kick, and fine moves have their own key. *Tap.*
4. **Half a beat is a possible answer.** djay has a button for it. Four choices of whole beats don't cover it. *Ask* needs a clear way out, *Line* a half step.
5. **Sound decides, the picture helps.** In some tracks the snare looks bigger than the first beat. Listening must take one key, from every row and every choice. *Line, Ask.*
6. **An answer goes on to the next track, and undo brings you back to it.** Mail and photo programs work like this. *Line, Ask, Tap.*
7. **Every track can be repaired, also when the app is sure.** The app will be wrong without knowing it. *Ask* must offer this from the track list.
8. **The stick shows progress, room left and "you can pull it out now".** Copy only what changed. Then read the stick again before saying that it is ready. *All three.*

## 2. A wrong first beat

| Program | How you repair it | The same after a break | Source |
|---|---|---|---|
| rekordbox 7 | Load the track, choose the `1 PLAYER` layout, pause, open `GRID`. Move the music until the beat is under the red line, then click one button. Undo and redo are in the panel | Set the range to "current position or later", then click the same button | [Manual](https://cdn.rekordbox.com/files/20260807093645/rekordbox7.2.18_manual_EN.pdf), p. 77, 93, 157 |
| Serato DJ Pro | `alt + space` opens the editor. Clear the marker (`delete`) or the grid (`shift + delete`). Move to the beat, press `x`, then `Enter` to save | `x` sets another marker, made for changes of tempo | [Manual, older copy](https://images.equipboard.com/uploads/item/manual/64825/serato-dj-pro-manual.pdf), p. 55 to 59 |
| Engine DJ 2.3 | Open the grid controls, click `Downbeat Left` or `Right`. `Reset` brings the found grid back | Insert an anchor. The guide names no button that moves the one only from there on | [Guide](https://cdn.inmusicbrands.com/engine/Engine%20DJ%20-%20User%20Guide%20-%20v2.3.0.pdf), p. 9, 32 |
| djay Pro 6 | Tools bar, `Edit Beatgrid`, choose 1 beat or 1/2 beat, click an arrow until the line is on the one | [An anchor at the start and one at the end](https://community.algoriddim.com/t/change-the-downbeat-after-a-short-half-bar/44832) of the short bar | [Forum answer, December 2026](https://community.algoriddim.com/t/set-downbeat-from-waveform-view-gone-in-djay-pro-6/44025) |
| VirtualDJ | Right-click the track, `BPM Editor`, `Downbeat` moves by one beat. Or drag the anchor. An undo button appears after a change | Right-click in the picture: "Shift local downbeat left", or add and delete single beats | [Manual](https://virtualdj.com/manuals/virtualdj/editors/bpmeditor/index.html) |
| Lexicon | Load the track, `Edit Grid`, put the play position on the beat, then `Shift` and click "move marker here" for the whole grid | Add a new marker at this position | [Manual](https://www.lexicondj.com/manual/musicplayer-beatgrid) |

**Source:** rekordbox draws the one in red, as we do (p. 93). Serato puts the marker on the nearest sharp sound (p. 57). In Engine, Lexicon, rekordbox and VirtualDJ, the button called "Tap" sets the **tempo**.

**We conclude:**

- All six work on one opened track at a time, in the pages that we read. None shows many tracks lined up on their first beat, as *Line* does. None shows four choices side by side, as *Ask* does. So we have no proof from others that these two work.
- None of these pages describes a list of tracks where the program isn't sure about the one.
- *Tap* uses a word that DJs know for something else. The screen must say "Tap on the one", not just "Tap".

## 3. What users complain about

These are single voices from forums. They show what can go wrong, not how often.

- **Off by one beat.** Engine users report it in [2018](https://community.enginedj.com/t/beat-grid-always-off-by-one-beat/9545) and [2023](https://community.enginedj.com/t/dnb-beat-gridding-off-in-engine-dj/49131). In the second thread, the red line is often on the snare of drum and bass tracks. The user calls repairing them all by hand not "a viable option".
- **The one moves inside the track.** An Engine user can make [the first half right or the second half, but not both](https://community.enginedj.com/t/downbeats-that-change-in-the-track/34373). They play techno and meet this often around breaks.
- **A trick with the tempo.** For a short bar in Engine, one user sets an anchor and [changes the tempo, often to double](https://community.enginedj.com/t/changing-downbeat-not-possible/43295). In djay, [the same doubling came by itself](https://community.algoriddim.com/t/change-the-downbeat-after-a-short-half-bar/44832) in a bar of two beats.
- **A repair that changes too much.** In djay 5, the small moves under an anchor [also moved the grid before it](https://community.algoriddim.com/t/please-improve-manual-beatgrid-edits/34709), says one user.
- **"Set" is gone.** djay 6 lost its "Set Downbeat" button. [Two users want it back](https://community.algoriddim.com/t/set-downbeat-from-waveform-view-gone-in-djay-pro-6/44025), and a third finds the arrows less clear. One needs two buttons now where one was enough.
- **No undo, and no reason.** Two Engine users [ask for undo](https://community.enginedj.com/t/changing-downbeat-not-possible/43295). In the same thread, the buttons look normal but do nothing. A new analysis helps, but nobody finds out why.

## 4. A wrong key

The key says which notes a track uses. DJs use it to choose tracks that sound good together.

- **Source, djay:** in 2024 the answer was that [the key can't be changed](https://community.algoriddim.com/t/fixing-incorrect-key-information-produced-in-analysis-possible/25394). In 2026 the Mac version has [right-click, `Edit Key`](https://community.algoriddim.com/t/ability-to-change-listed-key-macos/41320), or a double-click if a setting is on. The user who asked for it didn't know that it existed.
- **Source, Engine:** in 2019 a user asked how to correct a key, got no way to do it, and [bought Mixed In Key](https://community.enginedj.com/t/manually-change-key-in-engine-prime/18252).
- **Source, Mixed In Key 12:** you can change the key in a side panel. [A piano in the program](https://mixedinkey.com/learn-more/) lets you check the key by ear.
- **Source, Mixed In Key Studio Edition:** some music fits more than one key, so it [shows the most likely ones](https://mixedinkey.com/faq/mixed-in-key-studio-edition/). This is another product, for short sounds.
- **We conclude:** put the change on the key itself, in the list. Offer the two or three likely keys first, then all of them. Play a chord of each key over the track, so that you can hear which one fits. Our quiet `?` for a key that isn't sure is close to what Studio Edition does.

## 5. The stick

- **Source, slow:** in 2013, 225 songs took [more than two and a half hours](https://forum.djtechtools.com/t/rekordbox-exporting-to-usb-so-slow/53966) from rekordbox. Others in the thread blame cheap sticks. Engine users report [5 to 6 seconds per track](https://community.enginedj.com/t/export-speed-even-with-usb3-is-slow-low-cpu/4147) (2017) and [27 tracks in over an hour](https://community.enginedj.com/t/engine-dj-sync-manager-very-slow/39959) (2022).
- **Source, slow before it starts:** in May 2026, one user waits [18 minutes until Engine's sync window opens](https://community.enginedj.com/t/bug-report-engine-dj-5-0-1-severe-sync-manager-slowdown-library-performance-issues-sc5000-freezes/69200). It was 90 seconds before. The program also freezes after the stick is taken out.
- **Source, "ready" but not ready:** tracks written by rekordbox 7.2.12 [may not load on the players](https://rekordbox.com/en/2026/03/important-notice-regarding-rekordbox-v7212/). The maker took the version back in March 2026. Users had to look for tracks without a waveform by hand.
- **Source, what they show:** Engine shows [the size of the choice, the room on the drive and a progress bar](https://cdn.inmusicbrands.com/engine/Engine%20DJ%20-%20User%20Guide%20-%20v2.3.0.pdf) (p. 26). It refuses to eject while it works. rekordbox has [a progress bar with an `X` to stop](https://cdn.rekordbox.com/files/20260807093645/rekordbox7.2.18_manual_EN.pdf) (p. 108), and a button to click before you pull the stick.
- **Source, the way back:** Lexicon can bring in [only what was changed on the players](https://www.lexicondj.com/manual/all) since the last time, and lists the changes for each track.
- **Source, XML:** rekordbox reads [playlists from an XML file](https://rekordbox.com/en/support/developer/), a text file with a fixed form. Lexicon calls this way [very slow, with several big limits](https://www.lexicondj.com/manual/all).
- **We conclude:** a stick can be slow whatever we do. So show tracks done and time left, measured on this stick. Write new tracks first, and let people stop without losing what is done.

## 6. Outside DJing

| Program | What the source says | For us |
|---|---|---|
| Logic Pro | While the music plays, [press `D` on each downbeat](https://support.apple.com/guide/logicpro/improve-the-tempo-analysis-using-hints-lgcpb99c36d7/mac). `D` also starts the music. A few at the beginning are often enough. The program then has to calculate again | The closest thing to *Tap*. Do the same with one key, but show the result at once |
| Logic Pro | A clicked mark can [go to the nearest sharp sound](https://support.apple.com/en-lb/126835). When its own search for the beats fails, it asks you to [set the first downbeat by hand](https://support.apple.com/en-gb/guide/logicpro/lgcp85d272f0/mac), then to try again | One answer from a person, then the app does the rest. *Tap, Ask* |
| Photo Mechanic | One number key gives a photo its mark. A setting then [goes to the next photo by itself](https://home.camerabits.com/setting-up-photo-mechanic-quickstart-guide-to-preferences/) | *Ask*: 1 to 4 answers and goes on |
| Lightroom Classic | One user finds that going on by itself [comes back after being turned off](https://community.adobe.com/questions-675/auto-advance-default-setting-960592), and calls it a pain | Going on must be easy to see and to stop. *Ask, Line* |
| Mimestream | After a mail leaves the list, a setting chooses [the row below, the row above, or none](https://mimestream.com/help/user-guide/next-selection) | *Line*: after `Return`, the row below |
| Apple Photos | "Review More Photos" shows suggestions, and you [accept or reject each one](https://support.apple.com/guide/photos/phtad9d981ab/mac). You start it yourself and stop with `Done`. A wrong name can be corrected later | *Ask*: questions wait quietly, and you can stop at any time |
| Lexicon | After "done", [the next new track loads by itself](https://www.lexicondj.com/manual/all). But undo [asks first, and ends after 60 minutes](https://www.lexicondj.com/manual/undo-history) or a restart | Take the first. Undo should act at once |

**Source, tapping:** when people move in time with a beat, they [typically come a little before it](https://www.frontiersin.org/journals/human-neuroscience/articles/10.3389/fnhum.2013.00253/full), and the size differs a lot between people. One study says that this [isn't true everywhere](https://arxiv.org/abs/2107.03971).

**What speaks against each design (we conclude):**

- **Line:** it trusts the eye. The snare can look bigger than the one, and then the wrong edge fits best. Pulling is also easy to do by accident in a list.
- **Ask:** it only helps where the app has a doubt. In our invented library, 13 of 2,000 tracks are wrong while the app is sure. How many it will be with real music, nobody knows. Four choices also leave out half a beat, a wrong tempo and lines beside the kick.
- **Tap:** it is the slowest. Four taps, one per bar, take at least 5.5 seconds at 130 beats per minute (calculated), and a track with a break needs it twice. It also needs sound, so it doesn't work in a noisy or silent place without headphones.

## 7. What we couldn't check

- Serato's help pages refused us. We read a copy of its manual on another site. It has no date, and Serato has newer versions.
- djay's own page about its grid editor came back empty. What we say about djay comes from its forum.
- Engine's guide is for version 2.3. The current version is 5, and its buttons may be different.
- Superhuman's help pages refused us, so it isn't in the table. We didn't look at Things or Narrative Select closely enough to use them.
- How you change a key in rekordbox, Serato, Traktor and VirtualDJ. The rekordbox manual (p. 25) says that track information can be edited, but doesn't name the key there.
- The full list of what rekordbox's XML file can hold.
- Traktor. We didn't read its manual for this note.
- How long a repair really takes in any program. We found no measurement. The owner's test of the three designs will be our first.
