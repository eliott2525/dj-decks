# deck-play on a Raspberry Pi 5

[`pi.sh`](pi.sh) builds the [player without a window](../play) on a Raspberry Pi 5, plays it on a real sound card, and keeps a record of each try. It never uses `sudo`, and everything it makes is in `engine/target`.

**Nobody has run this on a real Pi yet.** [What we tested, and what waits for the Pi](#tested-and-not-tested).

## The first start

You need the Raspberry Pi 5 with its cooler and its 27 W power supply, a USB sound card with headphones, and the 64-bit version of Raspberry Pi OS Lite. A Pi 5 has no headphone socket.

**1. Get the project.** `git` is the only thing that Raspberry Pi OS Lite doesn't have yet:

    sudo apt update && sudo apt install git
    git clone https://github.com/eliott2525/dj-decks && cd dj-decks

**2. Look at the computer.** This changes nothing:

    engine/pi/pi.sh check

| Line | Means |
|---|---|
| `OK` | Good |
| `LOOK` | You can go on, but the numbers can be worse for it |
| `STOP` | Repair this first. Under it is how |

It looks at the Pi, the system, memory, disk, heat, power supply, processor clock, sound cards and tools.

**3. Build:**

    engine/pi/pi.sh build

It downloads the version of Rust that our tests use, only into this folder.

**4. Find the sound card:**

    engine/pi/pi.sh cards

It writes the exact words for the next step, such as `--card hw:CARD=Device,DEV=0`. `hw` is the card itself. It says `plughw` when the card can't play our kind of numbers itself, and Linux has to convert them.

**5. Play for 10 seconds,** with the volume low:

    engine/pi/pi.sh run --card hw:CARD=Device,DEV=0

You hear kicks, notes and noise that the tool makes up. `--track Song.mp3` plays a song of yours.

**6. Give the sound its right to go first.** `check` shows two commands with `sudo`, each with its reason. They are for the real tests, and you can undo both. Then log out and in again.

**7. Play for 30 minutes.** With `nohup` and `&` it goes on when you close the connection:

    nohup engine/pi/pi.sh run --card hw:CARD=Device,DEV=0 --minutes 30 >/dev/null &

After those 30 minutes, the last line of this list is the result. A run that you stop has no numbers:

    cat engine/target/pi/reports/all.txt

**8. Compare** today's engine with the one from before we [made it faster](../../chapters/02-the-sound-engine/README.md#step-6-faster-and-lighter). [How to read the answer](../play/README.md#two-versions-on-a-raspberry-pi-5):

    engine/pi/pi.sh compare --card hw:CARD=Device,DEV=0 --minutes 30

## The record

Each `run` makes a folder in `engine/target/pi/reports`, also when it fails. `all.txt` there has one line for each.

| File | What is in it |
|---|---|
| `how.txt` | The options, the end code, and what went wrong |
| `text.txt` | What the player said. When it couldn't start, the reason |
| `report.json` | [All numbers](../play/README.md#report). Under `card`: how it was opened, and its first errors with their time. Not there when it couldn't start, or was stopped |
| `computer.txt` | What `check` said just before |
| `cards.txt` | All sound cards at that moment |
| `card-opened.txt` | The rate, the blocks and the memory that Linux really gave the card |
| `kernel.txt` | What Linux said meanwhile about USB, sound, power and a lack of memory. Only when there was something |

The end code is that of `deck-play`: 0 is good, 1 means late, missing or broken, and 2 means it couldn't play. 130 means that you stopped it, 124 that it hung for longer than twice its time, and 137 that something else killed it.

You can share these files. They have no serial numbers and no name of the computer. Only `text.txt` can have the name of your track or the folder of a file in it, when one of them couldn't be read. Look at it before you share it.

## When something is wrong

| You see | Do this |
|---|---|
| "temporarily busy" | Another program has the card. `check` says which one |
| "no sound card has ... in its name" | Is it plugged in? `cards` lists what Linux sees |
| "can't play at 48000 Hz in a way that this tool knows" | Write `plughw:` in place of `hw:` |
| "Device disconnected" while it plays | The card was pulled out or lost its power. The run ends 5 seconds later. `kernel.txt` says which, and `check` looks at the power |
| "times, the card ran out of sound" (xruns) | Do step 6. Then try `--block 512` |
| Little holes, and the report is all good | One USB card [loses sound without a word](../notes/07-performance.md#7-the-raspberry-pi-5) with blocks under 96 |

## Undo

    rm -r engine/target                                    # what pi.sh made, with the records
    sudo rm /etc/security/limits.d/99-deck.conf            # the right to go first
    sudo reboot                                            # the clock of the processor is as before

`deck-play` doesn't start by itself. For a test, `nohup` does the same and leaves nothing behind. The real player, with its screen, does: [the deck starts by itself](startup/README.md).

## Tested and not tested

All of this ran on [GitHub's shared ARM machines](../../.github/workflows/pi.yml), on 2026-12-24. Their times mean nothing for a Pi.

| What | How it was tested |
|---|---|
| `check` and `build`, as a user without `sudo` | On Debian 13, which Raspberry Pi OS is made of, with 3 GB of memory. It built in about half a minute, used at most 1.4 GB, and changed nothing outside the project |
| `run`, a missing card and a sound server that dies | **Simulated:** in the same Debian 13, on a sound server that throws the sound away. Linux has no card there, so `cards` finds none |
| What `check` and `cards` say about a Pi 5 | **Simulated:** with folders that look like those of a Pi, written after the documentation and the source of Linux |
| A USB sound card: playing, pulled out, missing, in use by another program | **Simulated:** a USB card that QEMU makes up, on a pretend computer with the real Linux driver for USB cards |
| The command that lets the sound go first | On the same pretend computer, exactly as `check` shows it |
| `compare` | Both engines, without a sound card |

What only a real Pi can say:

- Whether `check` reads its power, heat and clock right. We have never seen the real answers.
- How long the build takes, and how warm the Pi gets.
- Whether a real USB card takes blocks of 256, and how it sounds.
- Whether 30 minutes pass without a late block or an xrun, with the fan, the power supply and the card that we will use.
- What happens when the power is weak, or the stick and the card share the USB sockets.
- How soon the sound starts after the Pi is switched on.
