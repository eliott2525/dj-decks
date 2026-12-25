# Is the sound card connected right?

**`card-check` proves with two cables that a Behringer UMC404HD plays and hears what we think, before anybody listens.** The cables bring the outputs of the card back into its own inputs. So the card measures itself, and the program says yes or NO.

Nobody has tried it on a real card yet. It was tested with a card that exists only in software.

## Before you start

- **No headphones and no speakers, anywhere.** Not in the card, not in a player, not in the computer. Bluetooth is off on the players, and their own speakers are mute.
- Two cables with two plugs at each end. The one from `PHONES` needs an adapter for that socket.
- Linux, and the card with its own supply.

```sh
sudo apt install libasound2-dev
cd mixer
cargo run --release -p mixer-card --features alsa              # some 20 minutes, most of it for plugs
cargo run --release -p mixer-card --features alsa -- --hours 2 # the card runs alone for 2 hours, and every pull is done 20 times
```

It says what to plug and which switch to set, and then waits for Enter. **No sound begins without an Enter.** To stop, type `stop` or press Ctrl-C: the note falls within 50 ms. After the first NO nothing is played any more, and it says in which order to put everything away.

Without a card, `cargo run --release -p mixer-card -- --pretend` shows a whole run. `--pretend 7` makes mistake 7 of `--mistakes`.

## The checks

| Check | What it asks | Cables |
|---|---|---|
| 1 | Do all switches and knobs stand right? By eye, twice | None |
| 2 | Does the card run alone without a gap, and are all inputs quiet? | None |
| 3 | Do outputs 1 and 2 come out of `PLAYBACK OUTPUTS A`, and nothing else? How long is a sound on its way? | A to inputs 1 and 2, then to 3 and 4 |
| 4 | Is `MIX` at its end? | B to 1 and 2, `PHONES` to 3 and 4 |
| 5 | Does `PHONES` play outputs 3 and 4, and never the room? | The same |
| 6 | Does turning `MIX` reach the room? Then 4 and 5 again | A to 1 and 2, `PHONES` to 3 and 4 |
| mixer | Our real mixer plays two notes. Do a closed slider and the headphones stay out of the room? | The same |
| 7, 8 | Is each player on its own inputs, left on the left, and not too loud? | One player |
| 9 | When one player goes, does the other play on? | Both players |
| 10 | Does the card come back as the same card after its cables were pulled? Then 3 again | Both players |

`--check 3` does only one of them. For 7 to 9 each player needs the notes that `--notes FOLDER` writes. Without players the program leaves these out and says so.

At the end it shows which socket plays which output, as measured.

## Why it can't be loud

- One last stage stands in front of the card. It lets nothing through above **-20 dB** below the loudest number. One number above it, or something that isn't a number, and all outputs are silent until the program ends.
- The same stage only opens the outputs that the check names.
- A note ends by itself after 25 seconds at most. It doesn't begin again when the card was away.
- It only opens the card with the USB number `1397:0509`, and never another one in its place.

**-20 dB is no promise for ears.** Nobody has measured how loud `PHONES` gets.

## What counts as yes

| | Limit |
|---|---|
| An input without any note | below -80 dB |
| An input that should have the note | above -90 dB at the pitch of the note |
| An input that should be silent | below -100 dB at that pitch. Between the two is a leak, and a NO |
| Outputs of the room, in check 3 | -37 dB [calculated from the maker's page], give or take 10. All four inputs within 3 dB |
| The other side of a player | at least 30 dB lower |
| A file that is 20 dB quieter | 19 to 21 dB lower |

They are proposals. The first real card will correct them. Each input is measured at the pitch of the note alone (930 and 1230 Hz), so hum and noise don't count as the note.

## Which check finds which mistake

Each mistake was made on the pretended card, with each check on its own and a person who doesn't look.

| Mistake | Found by |
|---|---|
MISTAKES

**What no program can find:** the ones marked in the table, a cable to the speakers, and how loud anything is for an ear. Checks 1 and 7 ask a person to look, and write the answer into the log.

## What is left afterwards

`card-check.log` has one line for each second and for each change. Its first lines explain every word in it. `--sound FILE.wav` also writes twelve tracks: the four outputs as the card got them, the four inputs, and what the mixer would play from them.

## What was tested

MEASURED
