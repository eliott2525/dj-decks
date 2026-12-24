# The deck starts by itself

You switch the Raspberry Pi on, and [the deck](../../../screen) is on the screen. No keyboard, no login and no desktop are needed.

**Nobody has done this on a real Pi yet.** [What we tested, and what waits for the Pi](#tested-and-not-tested).

## Put it on the Pi

First do steps 1 and 2 of [the first start](../README.md#the-first-start) on a Raspberry Pi 5 with the 64-bit version of Raspberry Pi OS Lite. Then:

    engine/pi/pi.sh build screen              # builds the deck. Only once, and again for each new version
    sudo engine/pi/startup/install.sh         # lets it start by itself
    sudo deck start                           # opens it now, without switching the Pi off

To see first what it would write, let it write into an empty folder: `engine/pi/startup/install.sh --into FOLDER`.

It changes no setting of the system. When a file of another program already has one of its names, it stops and changes nothing. `sudo deck remove` takes every file away again.

## When something is missing

| Missing | What the deck does |
|---|---|
| The screen | It looks for one every second, and comes up when the cable is in |
| The sound card | It opens, and says `No sound card` as long as no track is loaded. The sound comes when the card is plugged in. It never uses the sound of the screen |
| The stick | It says `No USB stick`, and finds one when it is plugged in |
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
| `/etc/systemd/system/deck-stick@.service`, `/etc/udev/rules.d/90-deck.rules` | Open a stick, read only |
| `/etc/deck.conf` | Your options |
| `/etc/issue.d/deck.issue` | One line above the login |

The deck runs as a user that only exists while it runs. That user can use the screen, the sound card, the touch and the keys, and can change nothing on the memory card. The login is always there behind the picture, and doesn't get the keys that you press on the deck.

## Tested and not tested

