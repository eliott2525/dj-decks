# Decks for Mac

Prepare tracks in a local window on Apple Silicon. Decks is built for macOS 13 or later and [tested on macOS 26 only](../DECISIONS.md). It shares the [music library](../library/README.md) with the command-line tool. A correction belongs to the sound in a file. Renaming that file leaves the correction intact.

## Try it

The app opens [the new window](window/README.md): the sidebar on the left, two decks on top, the music below.

1. Choose **Add music** and pick a small folder of music you can use. [Every song gets its BPM, beat lines, key and waveform](#two-passes), and you can use it at once. After quitting, Decks goes on by itself. **Edit** next to **Folders** in the sidebar shows your music folders, and removes one or finds one that has moved. Your files stay on the disk.
2. Search by title or artist, or click a column head to sort. A click on it again turns the order around.
3. Point at a song and press **A** or **B** to put it on a deck, or drag it there. Space plays and pauses, C is Cue.
4. Click or drag a waveform to move in the song. That never changes its beats.
5. Decks doesn't ask you to check anything. When you hear that the beat lines are wrong, open **Grid** on the deck and move them. A wrong key is corrected in **Song info**, in the menu of a right click on the song. Command-Z takes a correction back.

The list only marks a song when its file is missing, cut short or damaged, or when the analysis failed.

## Playlists and covers

1. Choose **New playlist** in the sidebar, or press Command-N, and type its name.
2. Drag songs onto the playlist, or press **+** on a song and choose the playlist.
3. Open the playlist and drag a song to another place. Delete removes it from the playlist. The song stays in your library.
4. The **···** button of a playlist renames or deletes it. **Deleted playlists** in the sidebar brings one back.
5. Command-Z takes back each of these steps.

Playlists of folders and M3U files follow your files, so you can't change them here. When a file is gone, its song keeps its place in your own playlist and says **File is missing**.

The covers come out of the music files. Decks keeps a small copy of each one beside the library, up to 400 MB in all, so it unpacks a cover only once. When a music file changes, its cover is read again. JPEG and PNG pictures work, up to 16 MB and 6000 pixels on a side. While a disk isn't connected, its tracks show no cover.

[This test](tests/playlists.py) sorts silent tracks in the real page with the real program, while the AI model works. Then it kills the program, and looks for the same order and covers. It passes in WebKit and Chromium on Linux. [Another one](tests/playlist_on_a_mac.sh) does it with a real mouse in the app on a Mac of GitHub, also with the effects open. Nobody has tried it with real music yet.

Times on a busy server, usually: in a library of 50,000 made-up songs with 100 playlists, 23 ms to save a moved song and 98 ms to read all playlists again (`cargo run --release -p decks-home --example sorting` in `library/`). A cover takes 9 ms with 600 pixels on a side, 36 ms with 1400, and 107 ms with 3000.

## Two passes

1. **The quick one.** Decks finds the BPM, the beat lines, the key and the waveform of all new songs, several at once. While a deck or the preview plays, it works on two at most.
2. **The AI model.** Then it listens to the songs one by one, to find the first beat of the bar. A song on a deck or in the editor comes next. The sidebar says how many are left.

You can add a folder at any moment. The AI model waits until the new songs are ready, and then goes on. When the model isn't sure, Decks keeps its best answer and doesn't ask you. A deck takes the better beats without a jump: its place, cue point and loop stay. What you set by hand always wins.

When a deck starts during the quick pass, each song that is being worked on first ends the step it is in. So for a moment there are still more than two.

Measured on 2026-12-24 with 32 made-up tracks of 5 to 7 minutes, half MP3 and half AAC, twice on each machine. Nothing played. "Before" is the version where every song waited for the AI model.

| | Mac, before | Mac, now | Linux ARM, before | Linux ARM, now |
|---|---|---|---|---|
| All songs have BPM, beat lines, key and waveform | 558 and 590 s | 41 and 33 s | 693 and 691 s | 19 and 19 s |
| The AI model has heard all songs | 558 and 590 s | 635 and 542 s | 693 and 691 s | 679 and 678 s |

The Mac is a virtual one at GitHub, an Apple M1 with 3 cores, so 2 songs at once. The Linux machine has 4 cores, so 3 at once. With 11 at once, on a Linux server, the quick pass took up to 1.2 GB of memory. Nobody has timed the new version on a real Mac yet. To do it, run `cargo run --release --example speed -- MODEL FOLDER` in this folder.

## Copy to a stick

**Copy to a stick**, at the foot of the sidebar, puts your music on a USB drive for the player, with its beats, keys, playlists and your corrections.

1. Put the stick in and choose **Copy to a stick**. Nothing starts yet.
2. Tick **All music**, or one playlist or more. Your own playlists keep their order. The window shows how much that is, which songs stay out because their file is gone or has changed, and which songs go off the stick.
3. **Copy** starts. Close the window and play on: the sidebar shows how far it is, and says when the stick is ready.
4. When the stick is pulled out too early, put it in again and choose **Continue**.

**Choose a folder instead…** makes the same copy in a folder on this Mac, to try the player without a stick. A new folder isn't there at all after a cancel, an error or a power cut, and an earlier copy still has everything it had. [How that works](../library/SPEC.md) is rule S10a.

To try such a folder:

1. Search and play it with [`deck-play`](../engine/play/README.md#a-stick-from-the-mac). It has no sound output on a Mac yet, so it writes what it plays into a sound file. This plays 8 seconds, and then loops 4 beats that begin on your grid:

```sh
cd engine
copy="$HOME/Decks tests/Decks test"
cargo run --release -p deck-play -- find "$copy"
printf '0 play\n8 loop 4\n24 end\n' |
  cargo run --release -p deck-play -- run --stick "$copy" --runs 1 --script - --save ~/Desktop/heard.wav WORDS OF THE TITLE
afplay ~/Desktop/heard.wav
```

2. Or open it in [the screen of the player](../screen/README.md), which finds the same playlists and plays through the sound output of the Mac:

```sh
cd screen
cargo run --release -p deck-screen -- --stick "$HOME/Decks tests/Decks test"
```

Close the player before you update that folder, and open it again afterwards. While it is open, it doesn't notice that the folder has changed.

What a copy to a folder can't do to your files:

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

Two decks stand above your music, to try a transition with your own songs. They decide nothing about the standalone player. The decks are the [engine](../engine/SPEC.md) and the sound is the [mixer](../mixer/SPEC.md), not a copy of them.

1. Turn the volume of the Mac down. Point at a song and press **A**, and at the next one and press **B**. Each deck waits on the first beat.
2. Play deck A. You hear what an audience would hear.
3. Press **Match tempo** on deck B. Now both have the same tempo.
4. Press the headphone button of deck B in the mixer. Then open the sound output in the mixer and choose **Headphones mix**. Decks asks once if only your headphones play this output, because everyone on it hears that mix.
5. Start deck B on a beat of deck A. Hold **−** or **+** until the beat lines stand above each other. Go back to **Master only**.
6. Raise the volume of deck B, turn the low of deck A down, then lower its volume. Pause deck A, turn its low back to the middle, and load the next song.
7. **Effects** opens one line: choose the effect and the channel, set the time and the level, and press the one button that turns it on and off.

What you hear depends on the output:

- One pair of headphones or speakers has one sound for everybody. **Master only** is the start. **Headphones mix** and **Split** (left ear the headphones, right ear the master) replace it for everyone on that output, and the window says so all the time.
- **Separate outputs** needs a sound card with four outputs: the master on 1 and 2, the headphones on 3 and 4. An Aggregate Device from Audio MIDI Setup also counts as one, but nobody has tried that.
- With four outputs or more, 1 and 2 always play the master, so only **Master only** and **Separate outputs** can be chosen there. Speakers that macOS calls speakers never get the headphones mix. On a device from Audio MIDI Setup that is made of several others, **Headphones mix** and **Split** can't be chosen.
- A headset in a call runs at 16 kHz. Decks refuses it and stays on the output before.

### When an output changes

This is a proposal. The owner hasn't tried it.

| What happens | What Decks does |
|---|---|
| The output is gone, was gone for a moment, plays on another socket, or has another number of channels | Silent as soon as Decks knows it. Both decks pause. No output opens until you choose one, also when the same one comes back. |
| You choose an output | It starts with **Master only**, without Cue. Until Decks has seen that it is the one you chose, it is silent. |
| The Mac takes another output, for example new headphones | Decks stays where it is. It tells you once, unless you chose the output yourself. |
| The same output runs at another rate, or stops asking for sound | Decks opens it again by itself. **Master only** and **Separate outputs** go on. **Headphones mix** and **Split** go back to **Master only**. |
| The Mac slept | Decks goes on, with the room in place of **Headphones mix** and **Split**. |

This prints what came out of each pretend output in 13 such stories, with two decks that differ only in the cued track. The last story breaks the rule on purpose, to show that the measurement sees a leak:

```sh
cargo test --locked pull_the_cable -- --nocapture
```

**What Decks can't see.** Go back to **Master only** before you pull a cable or plug something in.

- **A change that nobody tells.** Some sound cards switch from their headphone socket to their speakers by themselves, and stay the same output for macOS. When macOS says that it happened, Decks is silent from the next block on. When macOS only shows it, Decks sees it within about 150 ms while the headphones mix goes out, and within about 600 ms while it doesn't. When nothing shows it, the speakers play the headphones mix until you choose **Master only**.
- **What is on the cable.** Loudspeakers on a headphone socket, a splitter with headphones and loudspeakers, and a Bluetooth or USB device that is a loudspeaker all look like any other output. That is why Decks asks.
- **What is on outputs 3 and 4.** On an amplifier for films they are loudspeakers. When a device that is made of several others changes the order of its parts and keeps the number of channels, 3 and 4 can become other wires.
- **What a sound card does inside.** Some play outputs 1 and 2 on the headphone socket too, or have a knob or a switch that mixes 3 and 4 into the main outputs. Decks sends the right numbers, and the card can still mix them. Listen to each output before anyone else does.
- **The short listen in the song list.** While no deck plays, it goes through the output of the Mac, and none of this guards it.

Nobody has tried any of this with real outputs. It was tested with pretend ones only, on Linux.

Hot cues, sync and recording aren't in this window.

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

[A waveform only moves you in the song](../DECISIONS.md#mac-seek). Only **Grid** changes the beat lines.

| | How |
|---|---|
| Look | Pinch to zoom, or use **−** and **+** on the large waveform |
| Move | Drag the large waveform, or click the small one of the whole song |
| Correct | Open **Grid** on the deck. It moves the lines, sets the BPM, and **Bar starts here** puts the start of a bar at the blue line. Close it with Grid |

[scroll.js](window/scroll.js) draws both waveforms and moves them. It can't change a beat.

## Tests

In [the stick test at `77088cea`](https://github.com/eliott2525/dj-decks/actions/runs/53218976270/job/164804940025), WebKit missed a reinserted folder after eject. The FAT32 and exFAT runs passed. The [regression test](src/drives.rs) puts the folder back before the next scan with exactly the same free space. The old worker sent no update because the list looked identical.

On 2027-01-02 the [eject reply](BRIDGE.md#copy-to-a-stick) began updating the worker's record of what is visible. The regression test then received exactly one update. Both Rust drive tests and all 11 stick export tests passed on Linux. A quick reconnect on a Mac with a physical stick remains to be tested.

On 2027-01-01 [the keyboard test at `1832c739`](https://github.com/eliott2525/dj-decks/actions/runs/53214129895/job/164789616357) lost focus after closing Music folders. The [regression test](tests/page/music_in.py) moves focus before the browser delivers the close event. Both Chromium and WebKit returned focus to Edit before the fix. Both now keep it on the missing files button. The keyboard test also checks the fallback to Add music when the last file comes back.

The [reload test](tests/program/mix.py) exercises a reply arriving before the new window installs its bridge. In the [first run](https://github.com/eliott2525/dj-decks/actions/runs/53212975306/job/164785915559), Chromium exposed the HTML section named `decks` before the script ran. The test driver mistook it for a listener and stopped reading. The separate playback test checks that the track, position and sound survive a page reload.

[The Linux workflow](../.github/workflows/decks-prep.yml) runs Rust checks, drives the local page in WebKit and Chromium, and connects it to the actual Rust program over pipes with temporary silent WAV files. [One test](tests/passes.py) takes made-up songs through [both passes](#two-passes) with the real AI model. It adds a folder, plays and corrects songs in between, and stops and kills the program in each pass. [Another one](tests/journey.py) goes the whole way: it makes a playlist in the window, exports it while the AI model works, and lets a script press the buttons of the real [screen program](../screen/README.md). That finds the playlist in the same order, and loops the corrected song on its beats. A separate job cross-compiles the bundle and checks the executable, model and archive permissions. [The interface](BRIDGE.md) describes the messages that cross the window boundary.

On 2026-12-24 the [first Linux run](https://github.com/eliott2525/dj-decks/actions/runs/51555502280) passed six Rust tests and both browser tests. In the integration test a beat set to 0.501 seconds at 120 BPM and a key of A minor survived closing the program, reopening it and analysing with the model. The two silent WAV files and a broken file stayed byte-for-byte identical.

On the same day, at commit `f02dbe8`, the version with Test export and Mix passed [the Rust and window tests on Linux](https://github.com/eliott2525/dj-decks/actions/runs/51606845312) and [both scripts on a Mac of GitHub](https://github.com/eliott2525/dj-decks/actions/runs/51607956236). [What those can't show](#limits).

In a separate Chromium run at 960 × 560 with 2,000 test rows, nine search changes took 1.3 to 6.1 ms each, with a median of 3.2 ms. That measures the input handler and layout on Linux. It excludes painting and the time to load an uncached waveform.
