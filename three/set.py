#!/usr/bin/env python3
"""A set of a plan in real time: two players and the mixer, each one as a program of its own, while things fail.

  python3 three/set.py seed=7 minutes=120 trouble=random:6

## What it writes into its folder

`plan.json` is the plan, as `sets plan ... json` has printed it. `mixer-1`, `mixer-2` and so on hold what each life of the
mixer has kept with `--save`: `mixer/program/src/tape.rs` says how. `reports/a-1.json` is what the first life of player A says
about itself, when it came to its end. `samples.jsonl` has the memory of each program for each second.

`events.jsonl` says what really happened, one JSON object in each line, in the order in which it was written. It is written
while the set runs, and each line is whole as soon as it is there. `what` says what it is, and `at` is always the moment, in
seconds since the set began. The first line gives that moment on the clock of the computer (CLOCK_MONOTONIC, which is
`Instant` in Rust). A program that nobody planned to end, and a set that was stopped early, are in there too.

| `what` | When | What else is in it |
|---|---|---|
| `set` | The first line, at 0 | `zero`: this moment on the clock of the computer, in seconds. `seed`, `seconds`: from the plan. `rate`, `block`, `piece`, `late`, `drift`: how each mixer is started |
| `starts` | Just before a program is started | `who`: `A`, `B` or `mixer`. `life`: 1 for its first one, then 2. `folder` for the mixer: `mixer-1`. `planned` for a player: when the deck should begin to run. It really begins about 0.1 s after `at` |
| `clock` | Soon after a mixer has started | `life`, and `start`: when the clock of this mixer was at 0, in seconds of the set. So a moment of its tapes is `start` + nanoseconds / 1e9. `within`: it is at most so many seconds wrong |
| `ends` | When a program has ended | `who`, `life`. `how`: `crash` when somebody planned it, `end` at the end of the set, `alone` when nobody did. `code`: its exit code, or minus the signal |
| `turn` | Just before a control is moved | `control`, such as `Slider(A)`, and `value`. `sent`: false when nobody could hear it, because the mixer or the connection was gone. The mixer gets it later then, with `told` |
| `told` | Just before a question of the mixer is answered | `number` of the question. All controls that were ever moved are told, where they are at this moment |
| `fails` | Just before something fails | `failure`: its place in the `failures` of the plan, from 0. `kind` and `who`: as in the plan. `planned`: when it should have failed. `lasts`: how long it should last |
| `failed` | As soon as it has surely happened | `failure`, and `proof`: true when it was seen from outside, false when it didn't happen, null when nobody could see it |
| `mends` | Just before it is repaired | `failure` |
| `mended` | As soon as it surely is | `failure`. A program that is started again needs some more time after that |
| `seen` | When the mixer has answered `look`: when something has changed, and once a second | `life`, and its whole answer in `look`: `mixer/program/src/hands.rs`, `json` |
| `stands` | When a processor of the computer did nothing for a program that wanted to run | `cpu`, and `late`: for how many seconds. `at` is when it went on |
| `wrong` | When this program sees that something can't go on | `why`, in words. The set ends early then |
| `end` | The last line | `whole`: false when the set was stopped early |

A crash has no `mends`: the next `starts` of this player says when it is back, and for the mixer too. A failure really happened
at some moment between `fails` and `failed`, and it was over between `mends` and `mended`.
"""
