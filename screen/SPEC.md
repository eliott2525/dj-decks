# Building the screen

**We build one program that shows the approved screen and plays with the real engine: `deck-screen`. The same program runs in a window on a Mac and fills the panel of the player. The screen can freeze, and the music still plays on.**

This is the plan for the "We do" part of chapter 4 of the [roadmap](../ROADMAP.md). What the engine does is in [engine/SPEC.md](../engine/SPEC.md), and what is on a stick in [library/SPEC.md](../library/SPEC.md). Why we chose something is in [DECISIONS.md](../DECISIONS.md).

**The drawing of record** is the approved prototype, [`prototypes/deck-screen/screen/`](../prototypes/deck-screen/screen/). Every place, size, colour and word comes from its `screen.css` and its scripts, as the 7 inch panel shows it: 1280 x 720. Where this file says nothing, the prototype counts. Where both say nothing, do what a CDJ-3000 does, and write it down here.

The prototype above is a layout reference. The [first panel size](../DECISIONS.md#panel-size) and [landscape resolution](../DECISIONS.md#panel-resolution) set the hardware target. The [installed build](../chapters/05-onto-the-raspberry-pi/README.md#first-run) centres 1080 rows on a 1200-row display. A separate full-height touch trial still needs integration and a physical test.

## The parts

| Folder | Is | May not |
|---|---|---|
| `paint/` | Draws rectangles, shapes, words and pictures on the processor, in steps of the panel. Gives rows of pixels | Know what a deck is |
| `catalogue/` | All songs: lists, order, search. And the words that the source and the screen share | Read files, start threads, look at a clock |
| `controls/` | What each press does to the deck | The same |
| `look/` | What the three parts below share: what is true now (`Scene`), what comes in (`Input`), what they ask for (`Wish`), the colours and the icons | The same |
| `play/` | The waveform screen, and the drawn controls around the screen in a window (`body.rs`) | The same |
| `browse/` | The lists, the search and the question | The same |
| `face/` | Goes from one screen to the other | The same |
| `board/` | Turns what the [button board](../board/SPEC.md) says into what a hand does: a press, a tempo, a hand on the record, a nudge. Holds the numbers of the wheel and the slider (`Feel`), and finds the board on Linux (`port`) | Start threads, look at a clock, know the engine's state |
| `wheel/` | `wheel-check`: [measures a real wheel](wheel/README.md) with the reader of the board and the rules of `board/`. A program of its own, that runs in place of the player | Have rules of its own about the wheel, or say how it should feel |
| `shelf/` | Reads the stick or the folder: songs, covers and small waveforms. Brings a track to the deck with [`deck-load`](../engine/load/src/lib.rs), as `deck-play` does: first the sound, then its waveform, cover and beats. Has its own threads | Be waited for |
| `program/` | `deck-screen`: joins the engine, the sound card, the window or the panel, the keys, and the robot for tests | Hold rules of its own |
| `../library/cover/` | Reads the cover out of a music file that nobody can trust | Open anything else |

`cargo doc --open -p deck-look` shows the exact interface. The types in the code are the contract.

## Who waits for whom

| Thread | Does | Waits for |
|---|---|---|
| Sound card | `Player::fill` | Nothing |
| Keys, window, touch | Takes a press, and gives it to the deck at once with the moment it was made | The deck handle, which nobody holds for longer than one call |
| Buttons | Reads the button board, and gives each press to the deck at once with the moment the finger made it | The deck handle |
| Lights | Writes the lights of the button board | The cable, for up to 5 seconds. Nobody waits for this thread |
| Drawing | Asks the deck where it is, draws one picture | The deck handle. The news of the shelf only when there is some |
| Shelf | Reads the stick, the tags, the covers | The stick |
| Loading | Decodes one track, draws its waveform, finds its beats | The stick |

- **P1.** A press on the sound goes from the thread that receives it to the deck, and takes no lock that is held while something is drawn, read or searched.
- **P2.** The place on the screen comes from `Remote::report` for the moment the picture is made. No part of the screen counts time to know where the track is.
- **P3.** A picture that is the same as the last one is not filled in again.
- **P4.** When the drawing takes too long, pictures are left out. Nothing is caught up later: the next picture shows what is true then.
- **P5.** A crash of a part that reads files ends that reading, says so on the screen, and nothing else.

## What each press does

- **C1.** Play, Cue down, Cue up and Loop in go to the deck as they are.
- **C2.** Quantize, Key lock and Slip turn to the other state. As long as the deck hasn't done a press, the other state of what that press asked for, however late it answers.
- **C3.** Loop out makes the loop. While a loop is on, the same button leaves it. Not within 500 ms after it made the loop: a button that bounces must not.
- **C4.** `4 beat` and `8 beat` start a loop of 4 or 8 beats. While a loop is on, they make it half or double as long, as long as the result is from 1/32 to 64 beats. A loop without a number of beats counts as 1 beat here.
- **C5.** A key of the row of loop sizes: without a loop, it starts one of that size. The size that is on: it leaves the loop. Another size: it halves or doubles as often as needed, so the start stays. When that can't give the size, it leaves the loop and starts a new one.
- **C6.** A key of the row of jumps jumps that many beats. From then on the two jump buttons jump as many. They begin with 4.
- **C7.** Push back and Push on: the track runs 2% slower or faster than its tempo while the button is down. With both down, the last one counts. When it comes up, the other one counts again.
- **C8.** The tempo stays between -16% and +16%. A step counts from where the tempo was last put, and lands on a whole tenth of a percent.
- **C9.** A Loop in that waits for longer than 64 beats was a mistake: it is forgotten, with Loop exit, at most once a second.
- **C10.** Without beats, the loop sizes, the jumps, and `4 beat` and `8 beat` without a loop do nothing.
- **C11.** A jump to a part of the track that wasn't read yet does nothing: there would only be silence. Jumps that are still on their way count.
- **C12.** The lamps of the drawn controls, as on a CDJ. Play is lit while the track plays, and blinks while it stands still. Cue is lit on the cue point, and blinks when a push would make a new one. Browse and Search are lit while they are open, and the loop buttons with a loop.

## The button board

What the board counts as a press, and what its messages mean, is in [board/SPEC.md](../board/SPEC.md). Here is what the player does with it. **No real board, wheel or slider was ever used: every number here is a first value.**

- **B1.** Each button does what the button of the same name does on the drawn controls. Its press counts from the moment the finger made it, on the clock of the deck. The Browse knob is the knob: a click is one step, and its push is held and let go as in L8 and Q2.
- **B2.** The slider goes from -10% to +10%, as the box beside the tempo says. Half a millimetre on both sides of its middle is exactly 0, and the last half millimetre at each end is the whole 10%. Which end is faster is open.
- **B3.** A wheel that nobody touches does nothing: 4 of its 16,384 steps don't count, because its sensor trembles.
- **B4.** With a hand on top, the record is under the hand. One turn is 1.8 seconds of music, as on a record.
- **B5.** A wheel that the hand threw keeps the record until it is as slow as the deck, or stands still when it turned backwards. A throw is at least 1.5 times the normal speed away from that of the deck, and from standing still, as on the drawn wheel. Nothing is pretended: the wheel tells how it turns. A hand that comes back catches it. A throw also ends as on the drawn wheel: with Cue, which goes to the cue point, with a new track, and at both edges of the track. Thrown back over the start, the track begins at once, also when the record was already before it. The board waits 3 ms before it believes that a finger left, or 5 right after another change, and tells of a button that comes in that time first (B1 and B2 of [board/SPEC.md](../board/SPEC.md)). So a Cue that soon after a throw is still one under the hand: it sets a cue point, and the throw goes on. To know better, each Cue under a hand would have to wait that long.
- **B6.** What a wheel does after the record is with the deck again is no nudge, until it stands still or somebody pushes it. Otherwise each scratch would move the beat. Messages that were lost or came late change nothing in that, because each one says when the board made it. Neither does a sensor that was away for a moment, nor a hand that lay on the wheel before the board was there. When the sensor comes back before the board let go of a hand, the hand still holds the record.
- **B7.** Without a hand on top, on a track that plays, its way is a nudge: a twentieth of what it is on top, so a quarter turn moves the track by 22 ms.
- **B8.** When the board is gone, for any reason, everything that was held on it is let go, and a throw ends. What is held on a keyboard stays down, also when it is the same button: a button comes up when the last one lets go of it. A knob that was held loads nothing. A track that was started with Play plays on. When it comes back, a button that is still down does nothing until it was let go.
- **B9.** The lights show what the lamps of the drawn controls show (C12). They go out at each change, and at least every 80 ms, on a thread of their own: Linux lets a write wait for up to 5 seconds when a board hangs, and a held Cue must not wait for that. Lights that could not go out are tried again 10 ms later.
- **B10.** The player looks for a board four times a second, from its start to its end. With `--wait`, that begins when a screen is there. With more than one, it takes the first that opens. One that nobody may open is told once, in the log. The log has a thread of its own too: when nobody reads it, lines are lost, and no press waits.
- **B11.** The screen says when something is wrong, in orange, where it stands on each screen: under the title on the waveform, and in the line at the bottom of the lists. `The buttons don't answer` stays for as long as that is true. A fault that the board or its reader found stays for 4 seconds, with the words of `Fault`. How it waits for other messages: M1 to M3. A player that never had a board says nothing.
- **B12.** All numbers of B2 to B7 are in one file, `deck_board::Feel`. `--feel FILE` gives others: a name and a number on each line, such as `turn 1.8`. `Feel::write` makes the whole file. The drawn wheel keeps its own numbers: the engine has one set, and it changes with the wheel that moves. When one wheel takes the record out of the other's hand, the new numbers count from that touch on (rule 57a of [engine/SPEC.md](../engine/SPEC.md)).
- **B13.** On a deck that stands still, the edge moves the track, as on a CDJ (pages 49 and 51 of its manual): that is how a cue point gets exactly on the kick. One turn is 1.8 seconds, as with a hand on top. The manual of the CDJ-3000 gives no number, and that of the CDJ-1000MK3 says 135 frames of a CD, which is the same. The deck does what it does under a hand on top: you hear the track at the speed of the wheel, a loop stays on as long as the place is before its end, and quantize plays no part until Cue is pressed. Five things are different:
    - It stays between the first and the last frame, or the last part that was read, and comes back from there at once. What is read during a turn counts at once.
    - An edge that rested for 0.1 second must first turn by 0.4 degrees, 2 ms of music. That part is lost. The sensor of a wheel that nobody touches trembles, and one frame beside the cue point, a held Cue makes a new point and plays nothing.
    - Play makes a nudge of it at once. A nudge that still runs out when the deck stops moves nothing, and neither does an edge that still turns after Cue or while another track lands. It counts again after a rest of 0.1 second, or when it turns the other way. No manual says what a CDJ does there. Ours keeps the place where you stopped, and the cue point you made.
    - Cue, a jump, a loop and a finger on the whole track do what they do on a deck that nobody touches, also while the edge turns: it lets go first. After Cue, the deck stands on the cue point to the frame, and a held Cue plays from there. The board is sure of a press up to 5 ms after the finger made it, and the wheel goes on telling meanwhile. Then the press counts from the last thing that the wheel told.
    - After a pause in slip, Play starts where the edge put the track (W16).

## The waveform screen

- **W1.** The picture is always one unbroken stretch of the track, with the line of now in the middle. Before the start and after the end there is nothing.
- **W2.** It moves with the track. 10 widths, in seconds of music at the tempo that is set: 2, 3, 4, 6, 8, 12, 16, 24, 33, 48. It begins at 33. The knob goes from one to the next, clockwise is closer.
- **W3.** Each beat has a short mark at the top and at the bottom edge: white, or red for the first of a bar. Red marks are always the same. From far away the white ones go, before they become a grey band. **Never a hollow mark, a dashed line, or a word about a first beat or a doubt.**
- **W4.** When nobody knows the bars, all marks are white. Without beats there are no marks.
- **W5.** A loop is one coloured zone where it lies in the track. When it is narrower than the dark bar around the line of now, that bar has its colour. At its end the picture goes back with the sound, so what comes after the loop stays in view on the right.
- **W6.** After Loop in, the zone that Loop out would make now is shown paler (`v.would` in the prototype).
- **W7.** A part of a track that nobody prepared is empty in both waveforms until it was read, and fills in as it comes. The whole track always has its full width from the first moment. A prepared track has its whole waveform at once: see W18.
- **W8.** The waveform never flickers while it moves: which columns fall together on one pixel depends on the track, never on the place.
- **W9.** Beat loop and Beat jump open a row of keys under the waveform. One is open at a time. The same key closes it, Back too. Another track closes it.
- **W10.** The knob held for 600 ms opens Grid, and closes it again. In Grid, turning moves the red marks by one beat. Reset puts them back. When nobody knows the bars, the first turn puts a red mark on the beat nearest to now. It counts until another track is loaded.
- **W11.** Without beats, the keys of both rows are faint and do nothing, and so does Grid.
- **W12.** A touch on the track at the top opens the details over the waveform.
- **W13.** The time says what is left, at the tempo that is set. A touch shows the time that has passed. It turns orange when less than 30 seconds are left and the track plays, in the line at the bottom of the lists too. The minutes under the whole track count at this tempo as well.
- **W14.** With key lock off, the key shows how far the tempo moved it, in half tones: `8A+0.4`.
- **W15.** The player that is alone is the master. The other player is a small interface, `Other`: its beats stand above ours, the master is orange, and a key that goes well with it is green.

- **W16.** A finger on the whole track goes to that place, and slides along it. Only on a deck that stands still, as on a CDJ with its needle lock on. It leaves a loop. It can't go past the part that was read. After a pause in slip, Play starts there too, and not where the track would have been. Slip stays on for the next time.
- **W17.** What is touched is bigger than what is drawn: 9 mm on a screen of 7 inches where there is room, and 8 mm where two keys stand over each other.

- **W18.** Where the sound of a prepared track isn't there yet, both waveforms are dark, at a quarter of their light. A white upright line stands where the part ends that is there, and the white line under the whole track ends there too. It moves to the right while the rest comes, and stays where it is when the rest doesn't come. When less than half a second is missing, or the file was read to its end, nothing of this is drawn. It's our own drawing: a CDJ-2000NXS2 has a cache meter, a thin bar under the whole track (page 18 of its manual), a CDJ-3000X only shows a sign when all is there (page 25), and the manual of the CDJ-3000 shows nothing.

## Loading, and what is on the deck

- **D1.** When a song is chosen, the screen goes back to the waveform at once.
- **D2.** Until the new track can sound, the old one stays on the deck, and plays on when it played. The title on top is the new one, with `Loading` in place of the facts.
- **D3.** When the song can't be loaded, the old track stays, and the top says so for 4 seconds, with the reason: `This file can't be played: unknown kind of file`, or `Not loaded: the stick was pulled out` when the file isn't to blame (M5).
- **D4.** A new track lands paused on its first frame. It doesn't start by itself, also when the last one played. Play that is pressed on a deck that stands still, while a track is on its way, is for that track: it starts when it lands. A second press takes it back. A deck doesn't stand still while Cue plays it, or while a press that can start it is on its way. The other keys that move a track do nothing until then. When it isn't there after 2 seconds, something is wrong with the stick, and all keys work on the old track again, so there can be music. When the old one was started since the choice and still plays, the new one lands playing, and the music goes on. Here too, a Play counts from the moment it is pressed.
- **D5.** Only the newest choice counts. An older one that is still being read is dropped.
- **D6.** A track is on the deck as soon as its first second is decoded. The rest comes while it plays.
- **D7.** A prepared track brings its waveform, beats, bars, BPM and key at once. The beats are only used when the file is the one that was analysed ([library/SPEC.md](../library/SPEC.md)). Until that is sure, it has none. When its stick goes before all of it was read, nobody can be sure any more. The waveform of the library stays, dark where the sound is missing (W18), and so does its line in the lists. The deck gets the beats that the finder hears in the part that is there, all white, because the finder never says where a bar begins.
- **D8.** A track that nobody prepared gets its waveform while it is read, and its beats when it is whole. Also when the finder isn't sure, as with a prepared track, and without a word about it (W3). Only a track without a steady beat gets none. They come with `Press::Beats`, so nothing jumps. It never gets bars by itself.
- **D9.** A file that is cut plays as far as it goes. The part that is missing stays empty, or dark (W18). When no news came within 3 seconds that its stick is gone, the screen says `Only a part of this file can be read`. A file that is damaged somewhere, and was read to its end, is silent at that place, and everything after it is where it belongs. The screen says nothing about that.
- **D10.** When the stick is pulled out while a track plays, it gives nothing for a second, or another source is put in, the part that was read plays on. When the whole track was read, nothing changes. When not, and the place comes within 8 beats of the last part that was read, the deck starts a loop of 4 beats there, as a CDJ does. The loop always lies inside what was read: with too little left after the place, the deck first goes back a whole number of loops, at most 8 beats, and near the start of a track the loop gets shorter, down to half a beat. Without beats, it plays to the end of what it has and stops. A Play that is pressed while that end is still heard meant to pause, and one that comes later finds nothing to play and stops again. When the stick comes back, the rest of this track doesn't: it has to be loaded again. From then on, a jump or a finger lands at least 5 beats before the last part, so the loop fits. A file that was read to its end, and is only damaged, plays to that end.
- **D11.** On a deck without a track, the waveform screen shows its empty places, and one line in the middle of the waveform says what to do (N rules).

- **D12.** All of a track is in memory while it plays: about 1.3 GB for an hour. One that needs more than a third of the memory of the computer can't be played (2 hours with 8 GB). The same for one that says it has fewer than 4,000 or more than 768,000 samples a second. When a file doesn't say how long it is, its size does, roughly. An MP3 without its length is taken to be as long as its first sound makes it look, and after a quiet start that is too long. No file is refused for such a guess: only when it is too long even with the most that an MP3 packs into a second. The screen shows the guess until all of the file was read, and then the real length. When a file says more than a file of its size can hold, the size counts too: exactly for a WAV and an AIFF, and with a careful limit for packed sound. One that gets longer than it said, or than the guess, ends at that third. All the tracks in memory together get two thirds. A track that left the deck can stay there for some seconds, because the search for its beats still reads it. So when somebody chooses very long tracks quickly one after another, the next one waits until there is room, and the track on the deck plays on. Meanwhile the screen says so ([M6](#when-something-goes-wrong)), and it never blames the stick or the file for it. After a minute it is refused: `Not loaded: the memory is still full`. [One piece of code](../engine/load/src/room.rs) says this for every program with a deck.
- **D13.** The BPM that was found for a track that nobody prepared stands in the lists too, until the stick or the folder is read again.
- **D14.** The sound never waits for the names in a file that nobody prepared. When the file was chosen before the list had them, its own name stands there first, and the ones from its tags take its place as soon as they were read. Tags that aren't there 1 second after the last of the sound don't come any more.

## The lists

- **L1.** Eight kinds, as in the prototype: Track, Artist, BPM, Key, Playlist, Matching, History, Added. Ten rows, that share the whole height. No moving waveform. The line at the bottom shows what plays, and a touch on it goes to the waveform.
- **L2.** The knob moves the chosen row, one row for one step. Turned fast, it goes further (`reach` in `core/stage.js`), and a big letter says where it is, for 450 ms after the last step.
- **L3.** The chosen row has at least 2 rows around it while the knob turns, except at the ends of the list.
- **L4.** A list never changes its order by itself. When more songs come, or the source changes, the chosen song stays chosen and stays in its row.
- **L5.** Each list remembers its place, its order and its direction for as long as the source is there.
- **L5a.** A touch on the head of a column sorts by it, a second one turns that around, and the list starts at its first song. A playlist opens in the order its owner gave it, as on a CDJ. There, and in History and the search, a third touch gives that order back. In a folder, each folder inside it is a playlist, in the order of the file names.
- **L6.** A finger that moves more than 24 steps pulls the list. A finger that leaves a row without pulling chooses it. On the chosen row it shows `Load`, and a touch on that at least 350 ms later loads. With the right side open, its key is there instead. In a list of names, a touch on the chosen row opens it.
- **L7.** All other keys work when the finger comes down.
- **L8.** A push of the knob opens a name, or loads the chosen song when it comes up. A push within 300 ms after a list was opened doesn't count.
- **L9.** The right side shows the song you are on: cover, BPM, key, title, artist, length, genre, album, when it was added. `Info` hides it, `Preview` shows small waveforms and covers in the rows. A fact that nobody knows is `–`.
- **L10.** Green: a song that was on the deck since the program began, and a key that goes well with the master. In the chosen row it is a lighter green, that can be read on the blue.
- **L11.** Sorting ignores accents, capitals and `The` at the beginning. A BPM or key that nobody knows comes last, in both directions.
- **L12.** The list of BPM begins at the tempo that plays, the list of keys at its key, when they have it. Matching begins at the song whose BPM is closest.
- **L13.** Matching: a key that goes well (`Key::goes_with`), and a BPM that must change by at most 5% to be the one that is heard. Without a key or a BPM on the deck, it says `Load a track with a BPM and a key first`.
- **L14.** An artist or an album that nobody knows is empty. In the list of artists they stand last, under `No artist`. Songs without BPM or key aren't in those two lists.

## The search

- **S1.** Each word that is typed must begin another word of the title, the artist or the BPM, in any order. `128` finds 128.0 and 128.5. Accents and capitals don't matter.
- **S2.** First the titles that begin with the text, then those that hold all its words, then the artists that begin with it, then the rest. In each, by title. `The` at the beginning of a title or an artist doesn't count, unless it was typed.
- **S3.** Only the letters that lead to a song are lit, as in `nextLetters` of the prototype, and Space only when another word can follow. With one song left, none can. A faint key does nothing.
- **S4.** With 50,000 songs, a letter shows its result within 50 ms on the ARM machine of GitHub.
- **S5.** Delete takes one letter away. Held for half a second, it goes on, 9 times a second.
- **S6.** The text stays when you only looked at the waveform. After a load, a search begins empty.
- **S7.** On the keyboard of a Mac, letters and digits don't type into the search: they stay the buttons they are, as on the player.

## The question

- **Q1.** On a deck that is paused or empty, a song loads at once. A deck counts as playing from the moment Play or Cue is pressed, also before anything is heard, and until its last sound is heard (rule 22a of [engine/SPEC.md](../engine/SPEC.md)).
- **Q2.** While a track plays, the knob or the key at the right, `Hold to load`, must be held for 350 ms. The row fills with green meanwhile. A shorter push loads nothing, and the key on the right turns orange for 1.2 seconds. Without the right side, the chosen row says `Hold to load` in the same orange.
- **Q3.** Then the screen asks: `Player 1 is playing. Replace the track?`, with the cover and the title of the new track, and the keys `Cancel` and `Load`. `Load` is chosen. The knob goes from one to the other, a push takes it.
- **Q4.** For 300 ms after it opened, nothing answers it.
- **Q5.** Back and a touch beside the box cancel it, and stay in the list. Waveform, Browse and Search cancel it too, and do what they always do: from a list, Browse goes to the waveform. So the waveform is one push away here too, and two touches. It closes by itself when the track stops playing.
- **Q6.** The question goes away when its song does: the source changed, or was pulled out.

## When something is missing

In the same places, with the same letters. Few plain words, in the middle of the list or of the waveform.

| | What it shows |
|---|---|
| **N1** No stick | `No USB stick`, on the waveform and in the lists. In a window also: `Open a folder of music`, a key that asks for one |
| **N2** It is being read | `Reading the stick`, `Reading the folder` or `Reading the stick in player 1`, and how many songs were found. Songs that were found can be used at once |
| **N3** Pulled out | The tile on the left turns grey. In the lists: `The stick was pulled out`, or `The folder is gone`. For the stick in another player: `No stick in player 1` when that player says so, and `Player 1 doesn't answer` when it says nothing. Nobody knows then whether the cable is out or that player is off. The songs can still be read, in grey, and none can be loaded. What is on the deck plays on (D10) |
| **N4** It comes back | The same stick, at the same place in the lists |
| **N5** Nothing on it | `No music on this stick`, `No music in this folder` or `No music on the stick in player 1` |
| **N6** It can't be read | `This stick can't be read` or `This folder can't be read`, and the reason in one line. Also for a folder that isn't there, or that the program isn't allowed to read, and for a stick without our library: `There is no library on this stick`. It looks again every now and then |
| Nothing on the deck, but music is there | `Press Browse and choose a track` |
| **N7** No cover | A plain square with a note |
| **N8** No key, no BPM, no length | `–` |
| **N9** A long name | It ends in …, and never pushes anything away |
| **N10** Another alphabet | It is shown with a font of the computer. On the player, Noto is installed |
| **N11** No sound card | `No sound card`, above what a deck without a track says. It goes away when a card is there. A deck with a track shows nothing about it |

- **N12.** The tile of a stick in another player has the number of that player in its top left corner, as on a CDJ-3000X (page 23 of its manual).

- **F1.** A cover is only read from a file up to 16 MB of picture and 6000 x 6000 pixels, JPEG or PNG. Anything else, or anything broken, is no cover. It uses at most 200 MB of memory for a moment, and never ends the program.
- **F2.** Tags in a file that nobody prepared can be wrong in any way: too long, empty, not text. A name is cut at 500 letters.
- **F3.** A folder is read with everything inside it, up to 100,000 files, and 32 folders below the one that was opened. Links to folders are left out. Songs show with their file name first, and get their names when the tags were read.
- **F4.** The program writes nothing on the stick or in the folder.

## When something goes wrong

All these words are orange, and there is one place for them on each screen: the line under the title on the waveform, and the line at the bottom of the lists. No source says what a CDJ-3000 writes there when a link is lost, so the words are ours. Pioneer keeps the same causes apart: its service manual has separate numbers for a file that can't be played, a file that isn't there, and a device that doesn't answer.

- **M1.** One message at a time. It stands in place of the facts about the track, or beside `Loading`.
- **M2.** A song that can't be loaded comes first, because a hand has just asked for it. Then what happened once, the oldest first. What is still true comes last, because it is still there afterwards.
- **M3.** The time of a message only counts while it can be read: not while another one stands there, and not behind the question. It stays for 4 seconds. One that is true for longer stays as long as it is true, and goes when it isn't, but not before it could be read for 2 seconds. Only another choice of a song takes the last refusal away at once.
- **M4.** When the source goes, or can't be read, that stands over a track for 4 seconds. After that the grey tile says it. On an empty deck and in the lists it stands in the middle for as long as it is true, and that counts as read.
- **M5.** What the reader of the files says goes to the log in full. The screen gives a short reason, and never blames a file for a stick that was pulled out or a player that doesn't answer, whichever of the two news came first.
- **M6.** `Nothing comes from the stick`: a song that was chosen 2 seconds ago isn't there, or one on the deck didn't grow for a second. For as long as that is true. `Waits for room in the memory`, when the song waits for that and not for the stick (D12).

## The sound card and the panel

- **G1.** On the panel, the deck chooses the sound card by itself: a USB card, or else another one. Never the sound of a screen, even when it is the only one. `--card NAME` takes another one.
- **G2.** Without a card, everything goes on in silence, and it looks again every second. A card that comes back plays from where the deck is then. When the card breaks and keeps the engine, another engine goes on from the last block that the old one made: the place, playing or not, the tempo, the cue point, the loop, slip, the beats and all switches. Then it does what was pressed since, and a hand on the wheel stays on. How it does that is rule 26a of [engine/SPEC.md](../engine/SPEC.md).
- **G3.** With `--wait`, a panel without a screen looks for one every second. A mistake that waiting can't repair, such as a missing right, still ends the program and says why.

## The program

```sh
deck-screen                          # a window, or the panel when there is no desktop. Finds a stick by itself
deck-screen --stick PATH             # a stick, or a folder that our Mac app exported
deck-screen --folder PATH            # music that nobody prepared
deck-screen --panel [--turn 90]      # fills the panel, without the drawn controls
deck-screen --panel --wait           # the same, and waits when no screen is there. This is how the player starts it
deck-screen --robot                  # no screen and no sound card: a test tells it what to do
deck-screen --feel FILE              # other numbers for the wheel and the slider (rule B12)
deck-screen bench                    # times the drawing on this machine
```

**Keys.** Space Play · C Cue · I Loop in · O Loop out, Exit · 4 and 8 · ← → Jump · ↑ ↓ the knob · Enter push it · B Browse · F Search · W or Escape Waveform · Backspace Back · K Key lock · Q Quantize · S Slip · N and M Push · - and + Tempo, with Shift ten times as much · R Tempo 0. A letter counts by what is written on the key. 4, 8, - and + also without Shift on a French keyboard. A window that loses the keyboard lets all buttons go.

**The robot** reads one order per line, and answers each with one line of JSON. It is how tests press, touch and look.

| Order | Does |
|---|---|
| `down NAME`, `up NAME`, `tap NAME` | A button by its name in `Button::name`. `tap` holds it for 60 ms |
| `turn STEPS [RATE]` | The knob, with this many steps a second |
| `touch down X Y`, `touch move X Y`, `touch up X Y` | A finger on the screen, in steps of the panel |
| `finger X Y` | Down and up, 60 ms apart |
| `tempo PERCENT` | The slider |
| `wait MS` | Lets time pass, with pictures and sound |
| `stick PATH`, `folder PATH`, `pull` | Puts a source in, or pulls it out |
| `state` | What is on the screen and on the deck: see `Seen` in `look/`. `fault` is the message that stands there (M1), `waiting` how many more wait for it, and `refused` has the song with `why`. `source` has `is`: `none`, `reading`, `ready`, `gone`, `silent` or `unreadable`, and `player` for a stick in another player |
| `picture FILE` | Writes the picture as a PNG |
| `deck` | `state`, without what is on the screen |
| `card gone`, `card there` | The sound card is missing, or it is back |
| `scroll X Y DOWN` | Two fingers on a trackpad. With `--body` |
| `loop BEATS`, `jump BEATS` | As a key of the two rows, wherever the screen is |
| `other NUMBER BEAT BPM KEY playing\|paused [master]`, `other none` | What the other player does |
| `board plug`, `unplug`, `hang`, `start` | A pretended button board. Its hands are made up. Its rules, its messages and their reader are the real ones |
| `board down NAME`, `up NAME`, `tap NAME` | A button on it, or `hand`: a hand on top of the wheel |
| `board turn CLICKS [RATE]`, `board tempo PLACE` | Its Browse knob, and its slider from 0 to 100 |
| `board wheel SPEED [MS]`, `board wheel off\|on` | Its wheel gets to this many turns a second in this time. Its sensor stops, or answers again |
| `tape FILE` | Plays a recording of a button board, such as those in `board/recordings` |
| `freeze MS` | The drawing stands still for this long, while everything else goes on |

With `--clock steps` (the default) time only passes in `wait`, 1/60 second after 1/60 second, with a pretend sound card, so the same orders give the same answers. The shelf still works in real time: `wait` waits until it has nothing left to do, unless `--slow` is given. With `--clock real`, the pretend card asks for blocks on time from a thread of its own, and `state` counts late blocks.

## Tests

A test counts when it was really run. Tests of the rules are written by someone who doesn't read the code.

| What | How we know |
|---|---|
| The [chapter 4 test](../ROADMAP.md) | The robot plays, searches, and is back at the waveform in one press or one touch, from every list, a search and the question |
| The prototype and the program look the same | The same songs in both, picture against picture at 1280 x 720, for the waveform, near and far, a loop, each row of keys, the details, each list, the search and the question |
| The sound never waits | With the drawing frozen for 2 seconds, and with a stick that answers slowly or not at all (`test/slow_stick.sh`), on the real clock: no late block, and Play works |
| The button board | Pretended hands and the recordings of the board drive the real deck: Cue, search, load, loops, tempo, scratch, throw, nudge, and the cable that comes out while each is held (`program/tests/board.rs`). On Linux, a board that exists only in the kernel goes through the real `hidraw` (`program/tests/usb.rs`) |
| 60 pictures a second | `bench` on the ARM machine of GitHub: the slowest of 600 pictures takes less than 12 ms. A Raspberry Pi 5 is a guess until we have one |
| Many songs | 50,000 made-up songs: open, sort, run through and search |
| Nothing breaks it | Random presses and touches, damaged files, hostile covers and tags, a stick that goes at any moment |
