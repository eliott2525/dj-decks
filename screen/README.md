# The screen of the player

**`deck-screen` is the screen of our player with the real engine behind it. On a Mac or on Linux with a desktop it is a window, with the buttons and the wheel drawn around the screen. In the player it fills the panel.**

What it must do is in [SPEC.md](SPEC.md). How it looks was decided with [the prototype](../prototypes/deck-screen/).

## Try it

On a Mac with Apple Silicon and macOS 13 or later, get **Deck-Screen-Mac** from a finished [run of the tests](../.github/workflows/screen.yml), and open `Deck Screen.app` in it. Nobody at Apple has checked this app. When macOS blocks it, leave the security settings as they are and build it yourself.

With Rust installed, from this folder:

```sh
cargo run --release -p deck-screen                            # finds a stick by itself
cargo run --release -p deck-screen -- --folder ~/Music        # music that nobody prepared
cargo run --release -p deck-screen -- --songs 500             # no music needed: made-up songs with a beat
```

Linux needs `libasound2-dev` and `pkg-config`, and `--features card` after `-p deck-screen`. Without them it builds too, and has no sound.

A folder can also be dropped on the window. Cmd-O asks for one, and the window remembers it. `deck-screen --help` lists all keys and options.

## On the panel, without a desktop

```sh
deck-screen --panel                # turns the picture when the panel is higher than wide
deck-screen --panel --turn 270     # when it stands on its head
deck-screen --panel --wait         # waits for a screen that isn't there yet
```

It needs the graphics card (`/dev/dri`) and the touch and the keys (`/dev/input`): the user must be in the groups `video` and `input`, and no desktop may be running. Ctrl-C on a keyboard of the player ends it. Letters are where they are on an American keyboard.

It takes a USB sound card, or else another one, and never the sound of the screen. [How a Raspberry Pi starts it by itself](../engine/pi/startup/README.md).

**Not tried yet: a real panel, a real touch screen, a Raspberry Pi.** The tests use a graphics card and a touch panel that exist only in the kernel of Linux, when the test machine has them.

## With the button board

On Linux, in the window and on the panel, the player finds [the button board](../board/README.md) by itself, also when it is plugged in later. What each button, the slider and the wheel do is in [the plan](SPEC.md#the-button-board).

Linux lets only root open it. [`program/linux/70-button-board.rules`](program/linux/70-button-board.rules) says how to open it for the group `input`. On a Pi, [the installer](../engine/pi/startup/README.md) brings the same rule. No real board was opened with it yet.

Without a board, the robot pretends one. Only its hands are made up: its rules, its messages and their reader are the real ones.

```sh
printf '%s\n' 'board plug' 'wait 200' 'tap browse' 'wait 400' 'board tap knob' 'wait 300' 'board down cue' 'wait 500' \
  'board unplug' 'wait 50' 'picture gone.png' state | deck-screen --robot --songs 500
printf '%s\n' 'tape ../board/recordings/play-tap.tape' 'wait 3000' state | deck-screen --robot --songs 500
```

`--feel FILE` gives other numbers for the wheel and the slider, when a real one was measured. [`wheel-check`](wheel/README.md) measures the wheel.

## Tell it what to do from a program

`--robot` has no window and no sound card. It reads one order a line and answers each with one line of JSON:

```sh
printf '%s\n' 'wait 200' 'tap browse' 'wait 400' 'tap knob' 'wait 300' 'tap play' 'wait 5000' 'picture play.png' state |
  deck-screen --robot --songs 500
```

With `--stick PATH` or `--folder PATH` in place of `--songs 500` it plays real music. Time only passes in `wait`, so the same orders give the same answers. `--clock real` lives on the real clock, with a pretend sound card that counts late blocks.

## Tests

```sh
cargo test --workspace
cargo run --release -p deck-screen -- bench                                            # how long a picture takes
cargo test --release -p deck-screen --test robot -- --ignored --nocapture              # a minute of sound while the drawing stands still
screen/github-test.sh                                                                  # from the top folder: all of it on GitHub, Linux, Linux ARM and a Mac
```

With root on Linux, a button board can exist only in the kernel, with a real `hidraw`. Don't run this on a computer where a real one is plugged in:

```sh
sudo modprobe uhid
cargo test -p deck-screen --test usb --no-run                                          # says which file it made
sudo target/debug/deps/usb-... --ignored --nocapture
```

Two more tests need music. All of it is calculated, and `test/music.js` makes it:

```sh
bun test/music.js MUSIC
cargo run --release -p deck-shelf --example make_stick -- MUSIC STICK
test/slow_stick.sh target/release/deck-screen STICK                                    # a stick that answers late, and then not at all
uv run --with playwright python test/reference.py REFERENCE                            # pictures of the prototype
python3 test/compare.py target/release/deck-screen STICK REFERENCE OUT                 # the program in the same 26 states
```

## Limits

Found by agents that attacked it and didn't build it, one of them as a DJ. The rest of what they found is repaired.

- **Never tried** on a real panel, a real touch screen, a Raspberry Pi or a real stick. Loudspeakers, headphones and a real hand on a Mac haven't been tried either.
- **The button board was never tried** with real buttons, a real slider, a real wheel or a real cable. The numbers of the wheel and the slider are first values.
- **The button board can't open the lists.** It has no Browse button, and no Search, Waveform, Back, Quantize, Key lock or Slip either. On the waveform no touch opens the lists, so without a keyboard nobody gets there.
- **The Mac program doesn't read the button board.** Only Linux does.
- **A board that is plugged in for the first time brings its tempo.** The tempo goes to where the slider stands, also while a track plays.
- **The sound on a Mac isn't proved.** A Mac of GitHub, a virtual machine without a real sound card, had 36 late blocks in 14 seconds, and in the next run 1. Making a block took at most 24% of its time, so that Mac asked for it too late. On Linux, no block was late.
- **A track is held whole in memory** ([rule D12](SPEC.md)). A mix of more than about 2 hours can't be played with 8 GB, and the screen says how many minutes are too long.
- **Small letters.** On 7 inches, the smallest ones (15 of 720 steps) are 1.1 to 1.4 mm high: the names of the little boxes, the minutes under the whole track, the kinds on the left.
- **Red marks that were moved with Grid** are forgotten when the track is loaded again. Corrections that last are made in the Mac app.
- **A stick that hangs** without being pulled out says `Loading`, and after 2 seconds `Nothing comes from the stick`, for as long as it hangs. From then on the old track can be played.
- **A song that was only loaded, and never played,** is green and stands in History, as in the approved design.
- **The finger on the whole track** stops where the finger is, also with Quantize on.
