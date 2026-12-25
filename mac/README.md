# Decks for Mac

Prepare tracks in a local window on Apple Silicon, macOS 13 or later. Decks shares the [music library](../library/README.md) with the command-line tool. A correction belongs to the sound in a file. Renaming that file leaves the correction intact.

## Try it

Download the **Decks-Apple-Silicon** artifact from a successful [Linux build](../.github/workflows/decks-prep.yml). Expand the archive, then open `Decks.zip` and double-click **Decks**. This test build has no Developer ID or notarization. If macOS blocks it, leave the security settings in place and use the local build below.

1. Choose **Add folder** and pick a small folder of music you can use. Decks reads the files and saves each result in the [library on the Mac](../library/README.md#where-things-are). [First every song gets its BPM, beat lines, key and waveform](#two-passes), and you can use it at once. Cancel during analysis and choose **Rescan & resume**. After quitting, Decks goes on by itself.
2. Open **To check**. Search by title, artist or album. Click a title to select its row. The red line marks the first beat of a bar. A dashed line means the bar is unknown. Drag the waveform to line up a different beat while staying in the list. Left and Right move by one beat. Hold Option for milliseconds.
3. **Click any waveform** to open that track, or press Return on a selected row. Space plays or pauses. While it plays, the waveform moves and the playhead stands still. [Look around and click to seek](#looking-listening-and-correcting), then zoom in and check the attack against the beat lines. During playback press T on beat one to mark the nearest grid line as the start of a bar. **Loop 4 beats** repeats a bar from the marked beat. Set the first beat at the playhead, correct tempo or key, or create a missing grid by entering BPM.
4. Edits save as you make them. Command-Z undoes the last correction or the last change of a playlist in this session. Reset a field to use the analyser's answer again. **Next to check** stays in the editor. Escape or the back arrow restores your place in the list. Checked rows stay in place until the next search or filter change.
5. Quit, reopen and rescan. Check the same beat at the beginning and end of the track. Tell us where the grid first drifts off the kick.

**USB preview** compares the entire Mac library with the selected drive. It lists proposed track additions and removals. It does not import, repair, write, eject or format anything. Review the [disconnect risk on FAT32](../library/README.md#your-first-evening-with-it) before using a stick.

## Playlists and covers

The window for this is as plain as possible, and it decides nothing about how the library will look. [The messages](BRIDGE.md#playlists) stay the same with another window.

1. Choose **New playlist** and type its name.
2. Go to **All music** and drag tracks by their title onto the playlist. Or select a track and choose **Add to playlist…** at the top right. A track that is there already stays where it is.
3. Open the playlist. Drag a track to another place, or press Option with Up or Down. Backspace takes it out. The track stays in your library.
4. Drag a playlist in the sidebar to put it before another one. Its name is a field at the top. **Deleted playlists…** brings one back.
5. Command-Z takes back each of these steps.

Playlists of folders and M3U files stand under **From your folders**. They follow your files, so you can't change them here. When a file is gone, its track keeps its place in your own playlist and says **File missing**.

The covers come out of the music files. Decks keeps a small copy of each one beside the library, up to 400 MB in all, so it unpacks a cover only once. When a music file changes, its cover is read again. JPEG and PNG pictures work, up to 16 MB and 6000 pixels on a side. While a disk isn't connected, its tracks show no cover.

[This test](tests/playlists.py) sorts silent tracks in the real page with the real program, while the AI model works. Then it kills the program, and looks for the same order and covers. It passes in WebKit and Chromium on Linux. Nobody has tried it on a Mac or with real music yet.

Times on a busy server, usually: in a library of 50,000 made-up songs with 100 playlists, 23 ms to save a moved song and 98 ms to read all playlists again (`cargo run --release -p decks-home --example sorting` in `library/`). A cover takes 9 ms with 600 pixels on a side, 36 ms with 1400, and 107 ms with 3000.

## Two passes

1. **The quick one.** Decks finds the BPM, the beat lines, the key and the waveform of all new songs, several at once. While a deck or the preview plays, it works on two at most.
2. **The AI model.** Then it listens to the songs one by one, to find the first beat of the bar. A song on a deck or in the editor comes next. A line at the bottom left says how many are left, with **Stop** and **Go on**.

You can add a folder at any moment. The AI model waits until the new songs are ready, and then goes on. A song that only waits for the model isn't in **To check**. When the model is still not sure, it is. A deck takes the better beats without a jump: its place, cue point and loop stay. What you set by hand always wins.

When a deck starts during the quick pass, each song that is being worked on first ends the step it is in. So for a moment there are still more than two.

Measured on 2026-12-24 with 32 made-up tracks of 5 to 7 minutes, half MP3 and half AAC, twice on each machine. Nothing played. "Before" is the version where every song waited for the AI model.

| | Mac, before | Mac, now | Linux ARM, before | Linux ARM, now |
|---|---|---|---|---|
| All songs have BPM, beat lines, key and waveform | 558 and 590 s | 41 and 33 s | 693 and 691 s | 19 and 19 s |
| The AI model has heard all songs | 558 and 590 s | 635 and 542 s | 693 and 691 s | 679 and 678 s |

The Mac is a virtual one at GitHub, an Apple M1 with 3 cores, so 2 songs at once. The Linux machine has 4 cores, so 3 at once. With 11 at once, on a Linux server, the quick pass took up to 1.2 GB of memory. Nobody has timed the new version on a real Mac yet. To do it, run `cargo run --release --example speed -- MODEL FOLDER` in this folder.

## Test export

**Test export…** copies tracks into a folder on this Mac, arranged as on a USB drive, with their beats, keys and your corrections. It is there to try the player before anyone writes to a real stick.

1. Prepare a small folder and correct a beat. Choose **Test export…**.
2. Choose all music, or one playlist or more. Your own playlists keep your order. The window shows how many tracks and bytes that is, and which tracks stay out because their file is gone or has changed.
3. **Choose where…** opens the Mac's folder panel. The window then shows the name of the new folder: `Decks test`, or `Decks test 2` when that exists.
   Or choose an earlier export, such as `Decks test` itself. Then the window shows how many tracks are new, how many stay, and which tracks and playlists will be removed.
4. **Create folder** or **Update** starts. You can go on working and cancel at the bottom of the window. The AI model stops for the export and goes on by itself afterwards. While Decks prepares new songs, the export has to wait. After a cancel, an error or a power cut, a new folder isn't there at all, and an earlier export still has everything it had. [How that works](../library/SPEC.md) is rule S10a.
5. Search and play the copy with [`deck-play`](../engine/play/README.md#a-stick-from-the-mac). It has no sound output on a Mac yet, so it writes what it plays into a sound file. This plays 8 seconds, and then loops 4 beats that begin on your grid:

```sh
cd engine
copy="$HOME/Decks tests/Decks test"
cargo run --release -p deck-play -- find "$copy"
printf '0 play\n8 loop 4\n24 end\n' |
  cargo run --release -p deck-play -- run --stick "$copy" --runs 1 --script - --save ~/Desktop/heard.wav WORDS OF THE TITLE
afplay ~/Desktop/heard.wav
```

6. Or open it in [the screen of the player](../screen/README.md), which finds the same playlists and plays through the sound output of the Mac:

```sh
cd screen
cargo run --release -p deck-screen -- --stick "$HOME/Decks tests/Decks test"
```

Close the player before you update that folder, and open it again afterwards. While it is open, it doesn't notice that the folder has changed.

What it can't do to your files:

- It makes one new folder and touches nothing beside it. An update only changes the earlier export that you chose: copies of tracks and playlists that you didn't choose this time leave it, and the window names them before you say yes. When the newest list in that export is damaged, it can't name all of them, and says so. What a player had corrected in it comes to this Mac. Your music is only read.
- It works on the Mac's own disk only. A USB drive, another disk, a disk image and a network disk are refused. So are your music folders, where the copies would come back as new music, and folders that go to iCloud or to another cloud that macOS manages. Decks doesn't notice a program that copies a folder in its own way, so choose a folder that no other program watches.
- A new export is made in Decks' own folder, read again and compared with the originals. Only then it moves to the chosen place, in one step. After a cancel, an error or a power cut there is no half folder. What is left in Decks' own folder goes at the next start. An update is made inside the earlier export, and players find the old one until all of the new one is there.
- It starts only when 1 GB stays free on the disk.

## Limits

- One steady tempo and one bar alignment per track. A single grid cannot correct a tempo change or an extra beat partway through.
- The player previews the selected file through the deck decoder and Web Audio. It supports 8 to 96 kHz and skips files that announce more than 134,217,728 frames. Listening and loop timing still need a real Mac test.
- Avoid correcting the same track in two programs at once. The window checks for conflicting corrections before saving, but another program can still write between the check and the save.
- The test build runs without a server or analytics. The window only ran on Macs of GitHub, without a person. [One of those runs](https://github.com/eliott2525/dj-decks/actions/runs/51607956236) moved and clicked the mouse pointer of that Mac: it corrected a beat, made a test export through the Mac's folder panel, and opened Mix. It played no track on a deck, and the sound outputs there exist only in software. Permissions, trackpad feel, sound that somebody hears and real removable drives remain untested. The owner hasn't tried this version yet.

## Mix

A trial of two decks in the same window. It is there to try one transition with your own prepared tracks, and it decides nothing about the standalone player. The decks are the [engine](../engine/SPEC.md) and the sound is the [mixer](../mixer/SPEC.md), not a copy of them. Prepare stays as it is: your search, filter and place in the list are the same when you come back, and a correction made there reaches a loaded deck.

1. Prepare two tracks with a beat grid. Turn the volume of the Mac down. Choose **Mix**.
2. Press **A** on the row of the first track and **B** on the row of the second. Each deck waits on the first beat.
3. Play deck A. You hear the room: what an audience would hear.
4. Press **Match tempo** on deck B. Now both have the same tempo.
5. Turn **Cue/Room** to the middle, to hear both decks. Press the headphone button **Cue B** in the mixer. With **Room** chosen you can't hear it yet. Choose **Headphones mix**. Decks asks once if only your headphones play this output, because everyone on it hears that mix.
6. Start deck B on a beat of deck A. Hold **−** or **+** until the beat lines stand above each other. When they are far apart, pause deck B, press its **Cue** and start again: that is faster. Go back to **Room**.
7. Raise the fader of deck B, turn the low of deck A down, then lower the fader of deck A. Pause deck A, turn its low back to the middle, and load the next track.
8. Tell us about clicks, the feel of Play and Cue, and anything that you looked for and didn't find.

What you hear depends on the output:

- One pair of headphones or speakers has one sound for everybody. **Room** is the start. **Headphones mix** and **Split** (cue left, room right) replace it for everyone on that output, and the window says so all the time.
- **Separate outputs** needs a sound card with four outputs: the room on 1 and 2, the headphones on 3 and 4. An Aggregate Device from Audio MIDI Setup also counts as one, but nobody has tried that.
- With four outputs or more, 1 and 2 always play the room, so only **Room** and **Separate outputs** can be chosen there. Speakers that macOS calls speakers never get the headphones mix. On a device from Audio MIDI Setup that is made of several others, **Headphones mix** and **Split** can't be chosen.
- A headset in a call runs at 16 kHz. Decks refuses it and stays on the output before.

### When an output changes

This is a proposal. The owner hasn't tried it.

| What happens | What Decks does |
|---|---|
| The output is gone, was gone for a moment, plays on another socket, or has another number of channels | Silent as soon as Decks knows it. Both decks pause. No output opens until you choose one, also when the same one comes back. |
| You choose an output | It starts with **Room**, without Cue. Until Decks has seen that it is the one you chose, it is silent. |
| The Mac takes another output, for example new headphones | Decks stays where it is. It tells you once, unless you chose the output yourself. |
| The same output runs at another rate, or stops asking for sound | Decks opens it again by itself. **Room** and **Separate outputs** go on. **Headphones mix** and **Split** go back to **Room**. |
| The Mac slept | Decks goes on, with the room in place of **Headphones mix** and **Split**. |

This prints what came out of each pretend output in 13 such stories, with two decks that differ only in the cued track. The last story breaks the rule on purpose, to show that the measurement sees a leak:

```sh
cargo test --locked pull_the_cable -- --nocapture
```

**What Decks can't see.** Go back to **Room** before you pull a cable or plug something in.

- **A change that nobody tells.** Some sound cards switch from their headphone socket to their speakers by themselves, and stay the same output for macOS. When macOS says that it happened, Decks is silent from the next block on. When macOS only shows it, Decks sees it within about 150 ms while the headphones mix goes out, and within about 600 ms while it doesn't. When nothing shows it, the speakers play the headphones mix until you choose **Room**.
- **What is on the cable.** Loudspeakers on a headphone socket, a splitter with headphones and loudspeakers, and a Bluetooth or USB device that is a loudspeaker all look like any other output. That is why Decks asks.
- **What is on outputs 3 and 4.** On an amplifier for films they are loudspeakers. When a device that is made of several others changes the order of its parts and keeps the number of channels, 3 and 4 can become other wires.
- **What a sound card does inside.** Some play outputs 1 and 2 on the headphone socket too, or have a knob or a switch that mixes 3 and 4 into the main outputs. Decks sends the right numbers, and the card can still mix them. Listen to each output before anyone else does.
- **The preview in Prepare.** It goes through the output of the Mac, and none of this guards it.

Nobody has tried any of this with real outputs. It was tested with pretend ones only, on Linux.

Effects, filter, hot cues, sync and recording aren't in this view.

If you hear nothing, run `Decks.app/Contents/MacOS/Decks --sound-check` in Terminal. It opens each output for two seconds, in silence, and shows what came back.

[The tests](tests/mix.py) follow one transition with the real program on Linux and measure each output channel of a pretend sound card. [Another one](tests/on_a_mac.sh) starts the app on a Mac of GitHub, where the sound outputs exist only in software. There an earlier version opened an output, and came back after the sound service of macOS had stopped. It also moved along when macOS changed to another output, which Decks doesn't do any more. The script expects the new way, and hasn't run on a Mac since. It loads no track. Loudspeakers, headphones, a USB sound card, Bluetooth and sleep still need a real Mac.

## Build locally

With the Xcode command line tools and Rust installed, from this folder on an Apple Silicon Mac:

```sh
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --locked --release --target aarch64-apple-darwin
./package.sh
open target/Decks.zip
```

Packaging fetches the same checksum-verified Beat This! model as the library. Set `DECKS_MODEL` to an existing copy for an offline build. The native build compiles against the installed SDK and signs the result locally.

## Looking, listening and correcting

In the editor these are three things, and only the last one saves something.

| | How |
|---|---|
| Look | Drag the large waveform, or move two fingers to the side. Pinch to zoom: what is under the pointer stays there. With a mouse, hold Command and turn the wheel. The sound goes on. **Back to playhead** returns |
| Listen | Click either waveform. The sound goes on from there. Left and Right go from one beat line to the next, and with Option by 1 ms |
| Correct | Press **Edit beats** or E. Now a drag, and Left and Right, move the beat. E or Escape ends it, and each track opens without it. The buttons of the row First beat, and T while it plays, work at any time |

A loop of four beats that fits into the window runs in a picture that stands still. In the list nothing changed: a drag there still moves the first beat.

[The component](ui/scroll.js) draws both waveforms and moves them. It can't change a beat: a click only asks for another place in the sound.

## Tests

[The Linux workflow](../.github/workflows/decks-prep.yml) runs Rust checks, drives the local page in WebKit and Chromium, and connects it to the actual Rust program over pipes with temporary silent WAV files. [One test](tests/passes.py) takes made-up songs through [both passes](#two-passes) with the real AI model. It adds a folder, plays and corrects songs in between, and stops and kills the program in each pass. [Another one](tests/journey.py) goes the whole way: it makes a playlist in the window, exports it while the AI model works, and lets a script press the buttons of the real [screen program](../screen/README.md). That finds the playlist in the same order, and loops the corrected song on its beats. A separate job cross-compiles the bundle and checks the executable, model and archive permissions. [The interface](BRIDGE.md) describes the messages that cross the window boundary.

On 2026-12-24 the [first Linux run](https://github.com/eliott2525/dj-decks/actions/runs/51555502280) passed six Rust tests and both browser tests. In the integration test a beat set to 0.501 seconds at 120 BPM and a key of A minor survived closing the program, reopening it and analysing with the model. The two silent WAV files and a broken file stayed byte-for-byte identical.

On the same day, at commit `f02dbe8`, the version with Test export and Mix passed [the Rust and window tests on Linux](https://github.com/eliott2525/dj-decks/actions/runs/51606845312) and [both scripts on a Mac of GitHub](https://github.com/eliott2525/dj-decks/actions/runs/51607956236). [What those can't show](#limits).

In a separate Chromium run at 960 × 560 with 2,000 test rows, nine search changes took 1.3 to 6.1 ms each, with a median of 3.2 ms. That measures the input handler and layout on Linux. It excludes painting and the time to load an uncached waveform.
