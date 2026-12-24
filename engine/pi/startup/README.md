# The deck starts by itself

You switch the Raspberry Pi on, and [the deck](../../../screen) is on the screen. No keyboard, no login and no desktop are needed.

**Nobody has done this on a real Pi yet.** [What we tested, and what waits for the Pi](#tested-and-not-tested).

## Put it on the Pi

First do steps 1 and 2 of [the first start](../README.md#the-first-start) on a Raspberry Pi 5 with the 64-bit version of Raspberry Pi OS Lite. Then:

    engine/pi/pi.sh build screen              # builds the deck. Only once, and again for each new version
    sudo engine/pi/startup/install.sh         # lets it start by itself
    sudo deck start                           # opens it now, without switching the Pi off

Is a USB stick in already? Then pull it out once and put it in again. After the next switch-on this isn't needed any more.

To see first what it would write, let it write into an empty folder: `engine/pi/startup/install.sh --into FOLDER`.

It changes no setting of the system. When a file of another program already has one of its names, it stops and changes nothing. `sudo deck remove` takes every file away again.

## When something is missing

| Missing | What the deck does |
|---|---|
| The screen | It looks for one every second, and comes up when the cable is in |
| The sound card | It opens, and says `No sound card` as long as no track is loaded. The sound comes when the card is plugged in. It never uses the sound of the screen |
| The stick | It says `No USB stick` or `The stick was pulled out`, and finds one when it is plugged in |
| The deck itself: it stops with an error | It starts again after a second. After five times in a minute it gives up, and the screen shows why, above the login |

A stick must be FAT32 or exFAT, with the library that our Mac app writes. The deck only reads it, so you can pull it out at any moment without breaking it.

## The way back

None of these changes your music.

**With a keyboard on the Pi.** Press Ctrl-C. The deck closes, and the login comes up. Log in, and type `deck`. It lists what it can do:

| Type | What it does |
|---|---|
| `deck check` | Says what is there, what is missing, and what to do. It changes nothing |
| `deck log` | Shows what the deck said since the Pi was switched on |
| `sudo deck start`, `sudo deck stop` | Opens it, closes it |
| `sudo deck off`, `sudo deck on` | It no longer starts by itself, or it does again |
| `sudo deck remove` | Takes the deck off the Pi |

**From your Mac, over the network.** This works when you allowed SSH while you wrote the memory card. Type `ssh NAME@PI.local` with your own two names, then the same words as above.

**With the memory card,** when Ctrl-C does nothing and the network is silent:

1. Pull the plug of the Pi, and put its memory card into the Mac.
2. A small disk called `bootfs` appears. Make a new folder on it, called `deck-off`. In the Terminal, `touch /Volumes/bootfs/deck-off` does the same.
3. Eject the disk, put the card back and switch the Pi on. The login comes up in place of the deck.
4. Log in, with a keyboard or from the Mac, and type `deck check`. When all is well again: `sudo deck on`, then `sudo deck start`.

## Options

They are in `/etc/deck.conf`, and a newer version leaves them as they are. `DECK_OPTIONS="--turn 270"` turns the picture. `DECK_OPTIONS="--card NAME"` takes the sound card with this in its name. [All options](../../../screen/README.md).

## How it works

| File on the Pi | What it does |
|---|---|
| `/opt/deck/deck-screen` | The deck |
| `/opt/deck/deck`, `/usr/local/bin/deck` | The command `deck` |
| `/opt/deck/pi.sh` | Looks at the power, the heat and the sound cards for `deck check` |
| `/opt/deck/files` | The list of all that was written, for `deck remove` |
| `/etc/systemd/system/deck.service` | Starts the deck, and starts it again |
| `/etc/systemd/system/deck-ended.service` | Shows the login, and why the deck isn't there |
| `/etc/systemd/system/deck-stick@.service`, `/etc/udev/rules.d/90-deck.rules` | Open a stick, read only. The rule also lets the deck open the button board |
| `/etc/deck.conf` | Your options |
| `/etc/issue.d/deck.issue` | One line above the login |

The deck runs as a user that only exists while it runs. That user can use the screen, the sound card, the touch, the keys and the button board, and can change nothing on the memory card. The login is always there behind the picture, and doesn't get the keys that you press on the deck.

## Tested and not tested

All of it ran on [one of GitHub's ARM machines](../../../.github/workflows/pi-startup.yml), on 2026-12-24. None of it ran on a Pi.

| What | How it was tested |
|---|---|
| The program for the Pi | Built there in Debian 13, which Raspberry Pi OS is made of, with the same command as on a Pi. The tests of the changed parts passed |
| From the switch to the deck, without a key press | **Simulated:** [a whole pretend computer](test-boot.sh) that QEMU makes up, with Debian 13, a screen, a USB sound card, a USB stick, a keyboard and a memory card. The picture on its screen was the one that the deck must show |
| A song from the stick: the list, the choice, Play | The same, with three keys and a measuring tone of 1000 Hz. The tone was in the sound card's recording |
| No screen, no sound card, no stick, no graphics card yet | The same. Each part was plugged in later, and the deck went on by itself |
| The sound card, the stick and the screen pulled out while it runs, and plugged in again | The same |
| The deck crashes once, or each time | The same. It came back, or it gave up and showed the reason above the login |
| The three ways back, and the power cut in the middle | The same. Typed on the pretend keyboard, over SSH, and with a folder `deck-off`, made on the memory card while the computer was off |
| `sudo deck remove` | The same. Each file, folder and right was as before |
| Damaged sticks, strange names, two sticks with one name, a broken-off installation, files of another program | [With a folder that looks like a Pi](test.sh) and pretend commands |

What only a real Pi can say:

- How many seconds pass from the switch to the deck.
- Whether the picture comes on your screen, also when it is plugged in later, and whether the login comes back on it.
- Whether the touch works, and which side of the picture is up.
- Whether your sound card is chosen, and how it sounds.
- How warm the Pi gets, and whether it plays for two hours without a late block.
- Whether a stick and `deck-off` from a real Mac are read.
- Whether the deck may open the button board. The rule for it is there, and only its spelling was checked.

Two things that you should know:

- A song that is on the deck hides `No sound card`. Then only `deck check` says it.
- When the deck hangs without stopping, nothing starts it again. Then use the network or the memory card.
