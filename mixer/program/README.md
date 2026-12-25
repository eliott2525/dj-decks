# The mixer as a program, with its knobs

**`deck-mixer` mixes two players. With `--knobs`, the [board behind the real knobs](../../board/MIXER.md) turns its controls, on Linux.** `deck-knobs` shows what that board says, and measures its knobs. No real board was plugged in yet: everything here was tried with one that exists only in a computer.

How two players and the mixer work together, without a board, is in [`three/`](../../three/README.md). What a knob does in the mixer is in [the plan](../SPEC.md#the-hands).

## The first evening with a real board

1. **Put the program on the board.** The [description for the button board](../../board/README.md#put-it-on-a-pico-2) holds here too, with `mixer-firmware` in place of `firmware`, and `knobs` in place of `board` in the names of both files.
2. **Let Linux open it.** At first only root may. Copy [`linux/70-knob-board.rules`](linux/70-knob-board.rules) to `/etc/udev/rules.d/`, type `sudo udevadm control --reload && sudo udevadm trigger -s hidraw`, and plug the board in again. You must be in the group `input`, or sit in front of the desktop of this computer.
3. **Look at it.** In the folder `mixer`:

   ```sh
   cargo run --release -p mixer-program --bin deck-knobs
   ```

   It shows all 16 places, how often each button went down, `TIME`, both switches, and how many messages were lost. The light of a button is on while you hold it, and the columns follow the sliders and the main volume. Move everything once. Ctrl-C ends it.
4. **Measure each knob.** These are 52 movements:

   ```sh
   cargo run --release -p mixer-program --bin deck-knobs -- --measure marks.txt
   ```

   It asks for one movement after the other: left, the click in the middle, right, and the click again from the other side. Let go, wait a second, and press Enter. `again` starts this knob anew, `skip` leaves it out, `quit` writes nothing. A file that is there already stays until you type `yes`. One line of it looks like this: `HighA 50 2100 3980`. What a mark is made of is [rule 121](../SPEC.md#exact-rules-from-a-knob-to-a-number).
5. **Play.** Make a folder that only you may open, and start the mixer in it:

   ```sh
   mkdir -m 700 table
   cargo run --release -p mixer-program --bin deck-mixer -- --at table --knobs --marks marks.txt
   ```

   Its sound card is still a pretend one, so nothing is heard. The lights of the board show what the mixer does.

Use one of the two programs at a time. Both would write to the lights.

## When a knob looks wrong

| `deck-knobs` says | Look at |
|---|---|
| didn't move | Its wire to the converter, and its ground |
| didn't move, but another one did | The wires of the two are in each other's place |
| counts the wrong way round | Its two outer wires. Nothing has to be done, the file makes up for it |
| stops before its end, by more than 5% | The solder joints at its outer wires. The file makes up for it |
| the click is beside the middle, by more than 5% | Nothing. The file makes up for it |
| the click was at two places | The knob didn't rest in its click one time. Do it again |
| still went to and fro | Somebody's hand, or a loose wire |
| went to and fro at rest, by more than 0.3% | Its ground, and the supply of the converters |
| the converter doesn't answer | All knobs hang on three converters. The supply of these comes first |

The 5% and the 0.3% are first values, until a real knob was measured.

## What happens when something goes wrong

The rules are [139 to 143](../SPEC.md#exact-rules-the-board-and-the-program). In short:

| What | What you hear |
|---|---|
| No board at the start | Nothing, until one is plugged in. It is found within a quarter of a second |
| The cable comes out | The music goes on as it was |
| It is in again, and a slider was closed meanwhile | After 0.1 to 0.4 s it closes at once. One that was opened gets louder over a second |
| The program stood still for more than 0.1 s | Silence, until the board has said where the knobs stand now |
| The same, and the board isn't there | Silence for 1 s, at most 3. Then the music goes on with the last places, also those of a script |
| The board hangs, or its converter doesn't answer | The music goes on. No knob does anything until it answers again. The buttons go on when only the converter is gone |
| The program ends while your hand is on a button | It ends at once. The lights of the buttons blink from half a second later on |
| A script turns the same controls | The last word counts. The program says which knobs aren't where the mixer has them. When you move such a knob, what gets quieter goes there at once, and everything else over up to a second |
| Two boards are plugged in | One of them counts. The other one takes over when its cable comes out |

## How it was tested

- **In calculated time,** with every thread in any order: `cargo test -p mixer-program --test evenings`. One of the boards there has the [real rules](../../board/mixer-watch/src/board.rs), behind contacts and voltages that are made up. `KNOBS_EVENINGS=2000` makes more random evenings.
- **With real threads and a pair of sockets** in place of the cable: `--test cable`.
- **With a board in the kernel of Linux,** a real `hidraw`, and a program that is really frozen: `--test kernel`. It needs root and the module `uhid`, so it runs [on GitHub](../../.github/workflows/mixer.yml). Don't run it where a real board is plugged in:

  ```sh
  sudo modprobe uhid
  cargo test -p mixer-program --test kernel --no-run     # says where the test program is
  sudo target/debug/build/.../kernel-... --ignored --nocapture
  ```

[How late a hand is](../SPEC.md#what-was-measured) was measured with the sockets.

## Limits

- **No real knob, no real cable, no real board.** A write to a board that hangs was pretended with a pipe that is full.
- **When the program ends while Linux waits for a board that hangs,** Linux may keep it for up to 5 seconds.
- **When the whole computer sleeps,** the mixer doesn't notice it, and doesn't ask where the knobs are.
- **The sounds are still pretend ones.** `deck-mixer` opens no sound card.
