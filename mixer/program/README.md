# The mixer as a program, and its real knobs

**`deck-mixer` mixes two players. With `--knobs`, the board behind the real knobs turns its controls. `deck-knobs` shows what that board says, and measures each knob once.**

Nobody has a real board yet. Everything here was tried with pretended ones: in calculated time, on the real clock, and with a board that only the kernel of a computer has. How to start the mixer with two players is in [`three/README.md`](../../three/README.md). What the board says is in [`board/MIXER.md`](../../board/MIXER.md), and what the mixer makes of it in [`mixer/SPEC.md`](../SPEC.md).

## The first evening with a real board

This works on Linux only.

1. **Allow yourself to open the board.** Put this line into `/etc/udev/rules.d/70-knobs.rules`, then unplug the board and plug it in again:

   ```text
   KERNEL=="hidraw*", ATTRS{idVendor}=="1209", ATTRS{idProduct}=="0002", TAG+="uaccess"
   ```

   It is for whoever sits at the computer. Over SSH, use `GROUP="YOUR GROUP", MODE="0660"` in place of the last part.
2. **Look at it.** Run this in the folder `mixer`. Turn each knob and press each button: its place moves, its name gets brackets, and its light goes on. The columns of lights follow the two sliders and the main volume.

   ```sh
   cargo run --release -p mixer-program --bin deck-knobs
   ```
3. **Measure it.** It asks for 42 movements, one after the other: the left end, the click and the right end of each knob. Press Enter after each one. `again`, `skip` and `quit` work too.

   ```sh
   cargo run --release -p mixer-program --bin deck-knobs -- --measure knobs.txt
   ```
4. **Use it.** `deck-knobs` has to be closed first.

   ```sh
   cargo run --release -p mixer-program --bin deck-mixer -- --at FOLDER --knobs --marks knobs.txt
   ```

While it measures, it says when a knob doesn't move, when another one moves in its place, when it counts the wrong way round, when it stops more than 5% before its end, when its click is more than 5% beside the middle, and when it goes to and fro by more than 0.3% at rest. These three limits are first values, until a real knob was measured. The number for each end is the outermost place that was seen there, and 0.2% of the way inside of it, so that the end is always reached. The file is text, and one line looks like this: `HighA 38 2100 3992`. It asks before it writes over a file.

## What happens when something goes wrong

| What | What the mixer does |
|---|---|
| It starts without a board | It is silent, says so, and looks for one four times a second |
| The cable comes out | The music goes on with the last places. A button that was held is let go |
| The cable is in again | About 0.1 to 0.4 s later it knows the knobs. A slider that was closed meanwhile closes at once. One that was opened goes up slowly |
| The program was frozen for more than 0.1 s | It is silent until the board has said where the knobs are now. Old messages that waited in Linux don't count |
| It was frozen, and there is no board | It waits 1 s for one, and up to 3 s when a cable goes in and out. Then the music goes on with the last places |
| The board hangs, but stays plugged in | As without a cable, after 0.1 s |
| The converter of the knobs doesn't answer | The buttons go on, the knobs stay. After a freeze it counts as no board |
| A write to the lights waits for 5 s in the kernel | Only the lights wait. They have a thread of their own |

**No thread of the sound waits for the cable.** The thread that reads the board and the callback of the card share only single numbers, which each of them reads and writes without a lock.

**A script can turn the controls at the same time,** through the socket `hands`. For each control the last word counts. As soon as the board has said where its knobs are, only the board opens the mixer after a freeze. A script can't know that somebody closed a real slider.

## How late a hand is

Calculated, from the contact to the block that uses it:

| Step | At most |
|---|---|
| The board notices it and sends a message | see [`board/MIXER.md`](../../board/MIXER.md) |
| USB asks the board | 1 ms |
| The thread wakes up and tells the mixer | less than 0.1 ms on a computer that isn't busy |
| The card begins its next block of 128 frames | 2.7 ms |

A control never goes faster than from end to end in 50 ms. So a slider that is thrown from one end to the other arrives up to 50 ms after the hand, and a small move of a few percent at once. The mixer itself then needs [up to 30 ms](../SPEC.md) to follow without a click.

## Tests

```sh
cargo test -p mixer-program                     # in calculated time, and on the real clock with sockets
KNOBS_EVENINGS=5000 cargo test -p mixer-program --test evenings random -- --nocapture
```

With root on Linux, a board can exist only in the kernel, with a real `hidraw`. GitHub does this for each change. Don't run it on a computer where a real one is plugged in:

```sh
sudo modprobe uhid
cargo test -p mixer-program --test kernel --no-run     # says where the test program is
sudo target/debug/deps/kernel-... --ignored --nocapture
```

## Limits

- **No real knob, no real cable, no real board.** A write to a board that hangs was pretended with a pipe that is full.
- **When the program ends while the kernel waits for a board that hangs,** Linux may keep it for up to 5 seconds.
- **When the whole computer sleeps,** the mixer doesn't notice it, as without knobs.
