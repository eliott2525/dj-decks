# Measuring the wheel

**`wheel-check` runs beside the first real wheel. It says which way the wheel counts, how long a turn is, whether each touch comes, how the brake slows the wheel down, and which messages are missing.** It reads the [button board](../../board/README.md) with the same code as the player, so each number is what the player would do. It is for chapter 7.

**No real wheel was ever measured with it.** Its tests use pretended hands on a pretended wheel, and everything that comes from them says `SIMULATED`.

It says what the wheel does. How the wheel should feel is for a hand to say.

## Compare with a CDJ-3000

Use the [wheel feel decision](../../DECISIONS.md#wheel-feel) for this comparison. The current program still prints an older CDJ-2000NXS2 reference. Its setting differs from the test below.

**Start with the rim. Can you line up two kicks with one small push, without having to push back?** This is a proposed test. The DJ judges the feel. The program measures only our wheel.

### With just the CDJ

Use a familiar track with a steady kick. Switch sync and slip off and Vinyl mode on. Find the JOG ADJUST position you like and take a photo of the knob. Note the firmware version and the touch and release settings too. Keep those settings for the comparison.

- Start the rim moving very slowly with one finger. Reverse direction. Note any sticking or movement before the music responds.
- Give the rim a gentle push and let go. Then try a quick spin. A phone video from above can show how far the wheel rolls after release. Compare pushes that start coasting at similar speeds.
- Rest a finger on the top, then press until the track stops. Try near the middle and near the edge. Pull a kick back and forth, stop on it and lift your hand. Note what you feel and hear.

### With the prototype beside it

Use the same track, tempo, headphones and reference beat. For each attempt start slightly early or late by the same amount on both players. Alternate which player goes first. Keep the screen out of sight while lining up the kicks. Repeat in both directions. Count a second push only when the first one missed.

| What to record | CDJ | First build | Second build |
|---|---|---|---|
| Needed another push, starting early, out of 10 | | | |
| Needed another push, starting late, out of 10 | | | |
| Unwanted stops in 100 rim pushes, including a palm hovering over the top | | | |
| Missed presses or releases in 20 holds and short scratches | | | |
| Any sticking, wobble, overshoot or delay on reversal | | | |
| Which wheel would you choose for a set, and why? | | | |

Aim for zero false stops and missed presses. If one wheel needs more corrections, repeat the comparison with the order reversed. A small difference in one round is inconclusive.

If the wheel keeps rolling too far, adjust the brake. If it stops where you want but the kick moves too far, adjust the [rim sensitivity](../SPEC.md#the-button-board). Change one thing at a time. Use the [worksheet](WORKSHEET.md) for each setting. Once the first wheel feels at least as good to the DJ, build the second from the same drawings and repeat before choosing the parts for both players.

## Try it without a wheel

In `screen/`, with Rust:

```sh
cargo run -p wheel-check -- turns --tape wheel/known-turn.tape
```

[`known-turn.tape`](known-turn.tape) is one whole turn to the right with a hand on the top. The answer must be 16,384 steps and 1.8 seconds of music, give or take a few steps. `turns 2` on the same file must say `WRONG`, because one of the two turns is missing.

The other checks have pretended recordings too:

```sh
cargo run -p wheel-check -- pretend tapes
cargo run -p wheel-check -- all --tape tapes --to pretended
```

## With a wheel

Only on Linux, and only when Linux lets you open the board: [the file with the rule](../program/linux/70-button-board.rules) says how. **Close the player first.** Two programs that read the same board both send it their lights.

Stick a strip of tape on the wheel, from the middle to the edge, and make a mark beside it on the box.

```sh
cargo run -p wheel-check -- look       # shows the wheel while it turns, until Enter
cargo run -p wheel-check -- all        # the whole worksheet, step by step
```

`all` asks for six things, one after the other. For each one: hands off, Enter, wait for `Go`, do it, Enter. Then it shows the result, and you go on or do it `again`. When the cable comes out, plug it in and do that one again.

| Check | You do | It says |
|---|---|---|
| `rest` | Nothing, for a minute | How much the sensor trembles, whether the wheel creeps, and the least `still` that is enough. Less than 30 seconds says little |
| `turns` | One turn to the right, from mark to mark | Which way it counts, the steps of a turn, and the music that the player makes of it |
| `back` | 10 turns to the right and 10 back | Whether steps get lost on the way. The place where the wheel stood longest counts, so you may go too far and come back to the mark. Stay there for a second |
| `touch` | Lay your hand on it 10 times, and lift it | How many touches came, whether the touch flickers, and whether a gentle hand that leaves counts as a throw |
| `edge` | 10 pushes with one finger | Whether the edge counts as a touch, and how far the track moves |
| `throw` | 10 throws | How long the brake takes from 3 to 1.5 times the speed of a record, whether it is the same both ways, and which throws counted |

Every check also counts the messages that never came, and the longest wait between two.

It keeps everything in the folder `wheel-results`, and never writes over an older file. Each `all` gets a folder of its own, such as `wheel-results-2`, so take one for each setting of the brake.

- `rest.tape`, `turns.tape` and so on: the recordings. `--tape` measures one again, also with other numbers and on another computer. A try that you did `again` is kept as `turns-not-used.tape`.
- `worksheet.md`: the results, with room for what no program can see: the weight that starts to turn the wheel, a dry and a wet finger, a noise. [Here it is empty, to print](WORKSHEET.md).
- `feel.txt`: the numbers for the player, for `deck-screen --feel feel.txt`. Only `still` can change in it, and only when a wheel at rest trembles more than the player allows. The others stay as they were.

After that, choose `turn`, `edge` and `push` by hand, with music.

`wheel-check --help` shows all options. It ends with 1 when something is wrong, and with 2 when it couldn't measure.

## How far to trust a number

- **Lining up the tape** is the weakest part. A tape that is 2 degrees off is 3.3 mm off at the edge of a wheel of 190 mm, and `wheel-check` accepts that. It never changes `steps` because of it: the sensor of the proposal has 16,384 steps by its design. When the end is wrong by more, make 10 turns. A wrong count grows with each turn, and a badly placed tape doesn't.
- **A turn that isn't whole** is less exact. The sensor of the proposal can be wrong by about 1 degree inside a turn, always in the same place. After a whole turn that is gone.
- **The speed** is an average over the last 20 ms, because the player takes it that way. For the time of the brake that makes no difference: both ends of it come equally late.
- **What counts as a throw** depends on the track. A release must be 1.5 times the normal speed away from standing still, and also from the speed of the track. Beside a track that plays, that is 2.5 to the right and 1.5 to the left. The report names both, and the touches are also judged beside a paused track.
- **When a touch came late,** nobody can see it here. The recording only holds what the board felt, and not when the skin arrived. You hear it in a scratch.
- **The [CDJ-3000 service test](https://www.manualslib.com/manual/2530474/Pioneer-Dj-Alphatheta-Cdj-3000.html?page=72)** times the drop from 3 to 1.5 times normal speed. With JOG ADJUST centred, five left spins reaching at least 7 times normal speed must average 170 ± 20 ms. Fully light, one spin must take at least 380 ms. Our tool picks the middle time from both directions, including gentler throws. Use this as a reference only. Test small nudges separately.
- **The drag at low speed** needs a thread and small weights. The worksheet says where to write it.

## Tests

```sh
cargo test -p wheel-check
WHEEL_FILES=write cargo test -p wheel-check       # makes known-turn.tape and WORKSHEET.md again
```

They measure pretended wheels whose way is known: a turn, a turn the wrong way, lost messages, a sensor that goes away, a wheel that creeps, a touch that flickers, a brake that takes 0.17 seconds, and brakes that are not even. One test plays the known turn into the live part, over a cable that exists only in the computer and at its real speed.

With root on Linux, the whole worksheet runs with a board that exists only in the kernel, and with a real `hidraw`. A cable comes out in the middle of it. Don't run this on a computer where a real board is plugged in:

```sh
sudo modprobe uhid
cargo test -p wheel-check --test kernel --no-run          # says which file it made
sudo target/debug/deps/kernel-... --ignored --nocapture
```
