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

It says what to plug and which switch to set, and then waits for Enter. **No sound begins without Enter alone, after its question.** A word like `no` starts nothing. To stop, type `stop` or press Ctrl-C, at any moment, also while a note plays or the card runs alone for hours. With the usual blocks everything is silent 50 ms later. Longer or more blocks add what waits in them. After the first NO nothing is played any more, and it says in which order to put everything away.

Without a card, `cargo run --release -p mixer-card -- --pretend` shows a whole run. `--pretend 7` makes mistake 7 of `--mistakes`.

## The checks

| Check | What it asks | Cables |
|---|---|---|
| 1 | Do all switches and knobs stand right? By eye, twice | None |
| 2 | Does the card run alone without a gap, and are all inputs quiet? | None |
| 3 | Do outputs 1 and 2 come out of `PLAYBACK OUTPUTS A`, and nothing else? How long is a sound on its way? | A to inputs 1 and 2, then to 3 and 4 |
| 4 | Is `MIX` at its end? | B to 1 and 2, `PHONES` to 3 and 4 |
| 5 | Does `PHONES` play outputs 3 and 4, and never the room? | The same |
| mixer | Our real mixer plays two notes. Do a closed slider and the headphones stay out of the room? | A to 1 and 2, `PHONES` to 3 and 4 |
| 6 | Does turning `MIX` reach the room? At the end `MIX` has to show that it was turned. Then 4 and 5 again | The same, and at the end those of 4 |
| 7, 8 | Is each player on its own inputs, left on the left, and not too loud? | One player |
| 9 | When one player goes, does the other play on? | Both players |
| 10 | Does the card come back as the same card after its cables were pulled? Then 3 again | Both players |

**`MAIN OUT` is never used.** Its sockets look like those of `PLAYBACK OUTPUTS A` and play the same, but the maker's guide says that `MIX` also lets the inputs through to them. A cable that is there by mistake shows only in check 6, so the map is only sure about `PLAYBACK OUTPUTS A` after that one.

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

## Which blocks it asks for

**Three blocks of 128 frames,** the same for the outputs and for the inputs. Together they last 8 ms, and a longer pause of the program is a gap. When the card makes gaps, `--blocks 4` or `--block 256` gives more time and more delay.

- **From 16 to 1,024 frames in a block.** The mixer makes no click with any of them ([measured](../SPEC.md#what-was-measured)). But a block of 1,024 lasts 21 ms, and three of them make every hand and every sound 64 ms late. So take the smallest one that runs without gaps.
- **A card can round what it is asked for.** So the program reads back which rate, which block and how many blocks each direction really took. If one of them is different, it ends before anything runs, and says both numbers.
- **When the card comes back with other blocks** (check 10), it isn't taken, and that is a NO after a minute.

The line `card` in the log says which card, format and blocks it has.

## Which check finds which mistake

Each mistake was made on the pretended card, with each check on its own and a person who doesn't look.

| Mistake | Found by |
|---|---|
| The card is dead | 1, 2, 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| The card was away for a moment | 1, 2, 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| The driver reports a gap | 1, 2, 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| The card stood still for 60 ms, and nobody said so | 1, 2, 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| INPUT 1 hums | 2, 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| INPUT 1 hisses | 2, 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| MONITOR on A | 5, 6, mixer, and by eye in 1 |
| MIX clearly away from its end | 4, and by eye in 1 |
| MIX a little away from its end, 30 dB get through | 4, and by eye in 1 |
| MIX almost at its end, 45 dB get through | **No program.** Only by eye in 1 |
| MIX also reaches the sockets of the room | 6 |
| MONO pressed | 4, 6, and by eye in 1 |
| Left and right changed over at player A | 7 |
| Left and right changed over at player B | 8 |
| Cable 1 isn't in, or is broken | 3, 4, 5, 6, mixer, 7, 9, 10 |
| Cable 2 isn't in, or PHONES gives nothing | 4, 5, 6, mixer, 8, 9, 10 |
| Cable 1 in PLAYBACK OUTPUTS B in place of A | 3, 6, mixer |
| Cable 1 in MAIN OUT in place of PLAYBACK OUTPUTS A | 6 |
| Cable 2 in PLAYBACK OUTPUTS B in place of PHONES | 4 |
| INST on one input | 3, 7, and by eye in 1 |
| INST on all four | 3, 7, 8, and by eye in 1 |
| PAD pressed on one input | 3, and by eye in 1 |
| One GAIN knob turned up | 3, and by eye in 1 |
| Two GAIN knobs so high that both sides are cut | 3, 7, and by eye in 1 |
| All sides cut before the numbers are full | 3, 7, 8, and by eye in 1 |
| PAD pressed on all four | **No program.** Only by eye in 1 |
| +48 V on | **No program.** Only by eye in 1 |
| One charger for both players | **No program.** Only by eye in 1 |
| A player whose own volume can still go up | **No program.** Only by eye in 7 |
| The wire to INPUT 1 is broken | 3, 4, 5, 6, mixer, 7, 9, 10 |
| The wire to INPUT 2 is broken | 3, 4, 5, 6, mixer, 7, 9, 10 |
| The wire to INPUT 3 is broken | 3, 4, 5, 6, mixer, 8, 9, 10 |
| The wire to INPUT 4 is broken | 3, 4, 5, 6, mixer, 8, 9, 10 |
| The plugs of INPUT 1 and 2 changed over | 3, 4, 5, 6, 7 |
| The plugs of INPUT 3 and 4 changed over | 3, 4, 5, 6, 8 |
| The plugs of INPUT 1 and 3 changed over | 3, 4, 6, mixer, 7, 8, 9, 10 |
| The plugs of INPUT 2 and 4 changed over | 3, 4, 6, mixer, 7, 8, 9, 10 |
| The plugs of INPUT 1 and 4 changed over | 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| The plugs of INPUT 2 and 3 changed over | 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| The card gives its inputs shifted by one | 3, 4, 5, 6, mixer, 7, 8, 9, 10 |
| The card has outputs 1, 2 and 3, 4 changed over | 3, 4, 5, 6, mixer |
| The card comes back with two outputs | 10 |
| The volume controls of Linux move while the card is away | 10 |
| Linux moves the volume controls 2 seconds after the card is back | 10 |
| Another program takes the card while it is away | 10 |

**What no program can find:** the ones marked in the table, a cable to the speakers, and how loud anything is for an ear. Checks 1 and 7 ask a person to look, and write the answer into the log.

## What is left afterwards

A log in the folder `card-check` of your home, a new file each time. It has one line for each second and for each change, and also what was typed. Its first lines explain every word in it. `--log FILE` puts it somewhere else. `--sound FILE.wav` also writes twelve tracks: the four outputs as the card got them, the four inputs, and what the mixer would play from them.

## What was tested

Nothing here was measured on a real card.

**On the pretended card, in calculated time:**

- A right card passes all checks. Its map is right, the room arrives at -37.0 dB, and the delay is found to the frame: 316, of which 256 wait in two blocks.
- All 46 mistakes above, each with each of the 11 checks: 506 runs, and the table says what really happened. The five that no program can find pass the whole order of checks when nobody looks, and are found by a person who does.
- Nothing above -20 dB ever got to that card, in any run. The note has no step larger than its own wave: also when the program is stopped, when it panics, when the card goes and comes back, and with blocks from 64 to 1,024.
- `stop`, typed at 36 moments while a sound rises, is steady or has played for a second: the last of it leaves the card 40 ms later at most, with three blocks of 128. In the long run the card stands still within 0.1 s.
- The word `no` starts no sound in any check. No question about plugs comes while something still sounds.
- When nobody turns `MIX` in check 6, it says NO.
- The last stage was fed infinite and broken numbers and 640,000 random patterns of bits. Nothing above the limit left it.
- Between two blocks no memory is reserved.

**With ALSA, on `snd-aloop`:** a pretended card inside Linux, where whatever is played comes back. It is a perfect cable. So it proves that the program works with ALSA, and nothing about a UMC404HD.

- Each of the four outputs arrives on its own input at -20.0 dB, and the others get exactly 0.
- The delay is the same after each start: 768 frames, four times out of four, with four blocks of 256.
- When the program is late by 300 ms, a gap is counted. Both directions are linked and stop together, so nobody can tell which one it was. The note ends and doesn't begin again, and the card goes on.
- **On that rented machine, shared with others, three blocks of 128 were too few:** check 2 found gaps that really happened, after pauses of 12 ms. Three blocks of 256 had one gap in 33 seconds. Eight blocks of 128 and three of 512 ran 45 seconds without one. How a computer of our own does is not measured.
- A card that is in use is refused with a sentence. `snd-aloop` isn't taken in place of the real one.
- The program itself was run with typed answers: a check that passes, one that says NO, one without the word `silent`, one with `stop` while the note plays, and one that is stopped with Ctrl-C.

On GitHub, [`mixer.yml`](../../.github/workflows/mixer.yml) makes the whole table with the tests of the mixer. Its job `card` does a whole pretended run and the part with ALSA. When its machine has no `snd-aloop`, it shows a warning, and that part was built and not run. The kernel of GitHub's machines has had no such module so far, so there the job has only built this part. The five tests ran and passed on a rented machine with an ordinary Ubuntu kernel.

**Not known before the real card is here:** whether three blocks of 128 run without a gap on the computer of the mixer, how loud `PHONES` is in its middle, whether `MIX` reaches the room, how quiet the inputs are, how much one input hears of the one beside it (the pretended card has none of that, so checks 7 and 8 may say NO to a good card), and how Linux shows the card after its cable was pulled.
