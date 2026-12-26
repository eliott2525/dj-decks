# Three programs: two players and a mixer

**Each player and the mixer is a program of its own. When one of them ends, the other two go on, and it can start again beside them.**

![Two players and the mixer, and what goes from one to the other](connections.svg)

Nothing is played. The sticks hold numbers in place of music, and the sound card is a pretend one. It runs on Linux and needs Rust and Python, and nothing else. A test on one computer can't replace the two hours on two real players that end [chapter 11](../ROADMAP.md).

## Try it

```sh
python3 three/run.py
```

This builds the three programs, starts them, breaks them one after the other and repairs them again, in 40 seconds. Then it compares every number that went into the mixer and came out. Each line says `yes` or `NO `, and the program ends with 1 when there is a `NO `. A `?` means that the computer was too busy to say it. Then it ends with 3, and you can try again.

To break them yourself:

```sh
python3 three/run.py --hands
```

Type `a play` and `b play`, then `crash a`, `look`, `start a` and `quit`. `freeze` and `thaw` make a program stand still and go on. `--no-build` starts at once when the programs are built already.

However you leave it, nothing stays behind. [`guard.py`](guard.py) is a small process that notices when the trial has ended, also when its terminal is closed or somebody kills it. It ends the three programs, also a frozen one, and removes the folder. [`test_end.py`](test_end.py) closes and kills it at different moments.

## A whole set

```sh
python3 three/set.py seed=7 minutes=120 trouble=random:6
```

This plays a set of two hours in real time, while something fails about every ten minutes. The same words always give the same set. The songs are calculated. `sets plan` in [`sets/`](sets) makes up what the hands do and what fails, and `sets plan seed=7 minutes=120 trouble=random:6` shows it to you before.

- **What fails:** a player or the mixer crashes or freezes, a cable comes out, the sound card is gone or only stops asking, nobody hears the hands, a stick is gone, the disk with the logs is full, or other programs take all processors.
- **What it looks at:** whether each failure really happened, what the mixer said about it and how soon, how soon everything was there again, and whether anything was missing that nobody had planned. Once a second it writes down the memory, threads, files and time of each program.
- **`sets replay` plays everything again** that the mixer got, while the set still runs, and compares every number of the card. It gives the room on the disk back at once. The four outputs and both cables need 1.5 MB for each second.
- **When a program ends or stands still by itself,** the set stops at once, and shows what each program wrote at last. It also stops when the computer has less than 1 GB left on its disk.
- **Each player is played again too.** Its sound follows from its script alone. So the same deck in calculated time must give the same numbers, whatever happens around it.
- **`yes` means that somebody looked and it was right.** `NO` means that something was wrong, or that a reason is missing. What a failure of the plan explains is told with its number.
- **`?` means that something couldn't be judged,** nearly always because the computer had no time. One small process on each processor asks to be woken up every millisecond, and says when that came late. Linux also counts for how long each thread of the mixer had to wait for a processor. Such a standstill excuses only what happens at that same moment, and only for about as long as it lasted. Short ones count together when they need the whole 10 ms that a piece may be late, all within 0.3 s. The mixer also counts each block that it missed only because its sleeping thread was woken up too late. When it was just making the block, nobody can know that. So one block without a reason is a `?` on a computer that stands still all the time, and a `NO` on any other one. A wrong number is never excused.
- **How it ends:** with 0 when everything was right, with 1 after a `NO`, with 3 after a `?`, and with 4 when the computer had no time for most of the set.
- **How each program ends counts too.** A player that says that something was late ends with 1. That is only right when it was frozen in this life, when other programs took all processors, or when the computer stood still. A press or a hand has only 1 ms to spare, so a wait of 1 ms can be the reason for it. But each wait explains only what falls into it: the presses that come just then, and one movement of a hand for each millisecond. A report may only be lost when the disk was full at that moment.
- **Memory:** a program that needs more in the last quarter of its life than in the second one is found: 0.3 MB for the mixer, and 0.8 MB for a player, without its songs and the 3% that it needs on top of each one. The line says for how many lives that could be judged. A life of less than a minute is too short, and so is one in which too many songs were loaded. It also looks for more threads or open files than there were before, and for a program that needs more than half of a processor.
- **A player that freezes wakes up after 4.5 s at the latest,** also when the plan says longer. After more than 5 s, `deck-play` sometimes thinks that its card has gone, and ends by itself. That isn't repaired yet.

| Option | What it does |
|---|---|
| `--mount` | Puts the logs on a small disk of their own, which is really filled. It needs root, or `sudo` without a password. Without it, a program that lives while the disk should be full writes to `/dev/full` |
| `--keep FOLDER` | Keeps everything: 5.5 GB for each hour. `sets replay` begins when the set is over then |
| `--tapes FOLDER` | When something was wrong, what each player sent goes into a new folder, so that somebody can look for the reason. Put the files of `--events` next to it, and `sets replay FOLDER` judges the set once more. Until the end, the set needs as much room as with `--keep` |
| `--json FILE` | Writes the results into a file |
| `--events FOLDER` | Copies the plan, the events and the memory of each second into a new folder. That is some megabytes |
| `--build`, `--no-build` | Only builds the programs, or takes the ones that are there |

[`sets.yml`](../.github/workflows/sets.yml) plays such sets on GitHub, several at once. Its first lines say how to start them.

Everything that happens is written into `events.jsonl`. The beginning of [`set.py`](set.py) says what each line means. [`test_set.py`](test_set.py) gives it sets in which a failure never happens, a program ends without a plan, or one is stuck.

### What a set is made of

`sets plan seed=7 minutes=120 trouble=random:6` prints the diary of a set. With `json` it prints all of it, and with `count=100` a table: how often each thing fails at each moment, in 100 sets.

- **The songs:** 24 to 31 in two hours when nothing fails, mostly 28 (counted in 2,400 sets). Each one is calculated, lasts 5 to 7 minutes, and is on the stick of one player.
- **The DJ prepares the next song in the headphones:** loads it, finds the first beat, sets the cue point, plays it on the beat of the room, corrects it by up to 60 ms with a nudge or the edge of the wheel, and goes back to the cue point. Sometimes it is the wrong song, or the wrong button.
- **Then both songs play together** for 16 to 64 beats: the bass goes over, or the old song ends in the filter, an echo, the reverb, a loop that gets shorter, or cuts.
- **In between** there are loops down to 1/32 of a beat, jumps, scratches, slip, effects and small changes of the speed, five in four minutes. A hand on a slider sends up to 100 places a second.
- **When something fails,** the DJ needs 1 to 3 s to notice it. A short standstill is only put back on the beat. After a longer one, the other song comes in, or the same player loads the next one. While a stick is gone, its player can only play what it has.
- **What fails:** `random:6` breaks anything six times an hour, at any moment. `worst` breaks 37 to 102 things in two hours, mostly 85 (counted in 2,400 sets), at the moments that hurt most: while a song loads, exactly when the bass goes over, in the smallest loop, during a scratch, or just when another program comes back. In 46 of 100 of these sets one player is away for more than 36 minutes, and in 24 for more than 71.6, which is when a clock of 32 bits that counts microseconds has gone round once.
- **The clocks** of the two players and of the card run apart like cheap crystals: up to 50 millionths too fast or too slow. In one set of 16 they are 300 apart, the most that [rule 102 of the mixer](../mixer/SPEC.md) promises to bear.

**How we know that a plan is right.** A test makes more than 2,000 sets of two hours, and all of them keep these rules: no button reaches a program that is gone, nothing is loaded while the room hears that deck, the room is never silent without a reason, and the beats of two songs are at most 3 ms apart, unless a player has just failed. Each failure comes at the moment that the diary says. The real engine gets the same buttons in sets of ten minutes, and is where the plan says, within 1.5 ms (3.5 ms after a scratch without slip).

## What `run.py` breaks

| What happens | What must be true |
|---|---|
| Player A crashes with its slider up, and starts again | B loses not one frame, has no gap, and is heard from the place where it is. The mixer says who is gone |
| The cable of A comes out for 1.5 s | The deck of A goes on. Its sound comes back at the place where A is by then |
| Player B crashes and starts again | The same for A |
| A crashes and starts again behind a closed slider, without Cue | The room and the headphones are exactly 0 all the time |
| The mixer freezes for 3 s, and then four times for 0.15 s. Both sliders are pulled down each time | Both decks go on. Not one number gets out when the mixer wakes up |
| The mixer crashes. Both sliders are pulled down before it starts again | Both decks go on. Not one number gets out until a slider goes up |

**How it knows.** Each frame of a track holds a number that says which track it is and which place. So a frame that is missing, changed, twice or from the other player can't hide. What the mixer plays is compared with what the player sent, moved by the time that the mixer needs. [`test_look.py`](test_look.py) gives these checks recordings with one known fault each.

**When the computer is the reason.** Sometimes it wakes up the mixer too late, and the card gets no block. For a few seconds after that, the mixer reads both players up to 1 part in 1,000 faster, until its reserve is right again, and the comparison finds less of the track. The mixer counts such blocks itself. Then a check that fails just after one ends with a `?`, and `run.py` with 3. When the mixer needed too long by itself, it stays a `NO`.

## What goes from one to the other

- **Each player has a socket of its own,** a file in a folder that only you can open. No network is used. Only sound goes through it, and only from the player to the mixer.
- **A player waits for nobody.** The thread that makes its sound only puts it into a ring in memory. A second thread offers it to the system. When the mixer doesn't read, there is room for about 40 ms. After that, whole blocks are thrown away and counted, and the deck runs on.
- **Each block says which frame it begins with.** So the mixer knows when some are missing, and starts that input again. It never puts two pieces together that don't belong together.
- **The player looks for the mixer** every 50 ms, for as long as it isn't there. The mixer looks for nobody.
- **The outputs stay closed until the mixer knows where your hands are** ([rule 117](../mixer/SPEC.md)). It asks after its start, and after it stood still for more than 100 ms. The sliders and buttons come through a third socket, and whoever connected last has them.

`deck-play` counts in its report [what the mixer got, and what it didn't](../engine/play/README.md#report). `deck-mixer --help` lists what the mixer can do.

## What was measured

On GitHub's shared computers, on Linux and on Linux ARM, three times each. All 33 checks passed each time. The players send blocks of 256 frames, the mixer's card takes 128, at 48,000 frames per second.

| Question | Measured |
|---|---|
| What does B lose while A crashes, stays away for 2.6 s and comes back? | Nothing: 342,000 frames in a row, 7 s |
| And A while B does the same? | Nothing: 188,000 frames in a row, 4 s |
| Where are the decks when the mixer was frozen for 3 s, or gone for 2 s? | Exactly as much further as time went by |
| How soon does a new mixer get both players? | After 36 to 46 ms |
| How much later than the player does an output play? | 22.3 to 22.9 ms. 22 ms of it are the reserve and the limiter, and a real card adds its own |
| Does anything get out behind closed sliders? | Exactly 0 on all four outputs, after 24 short standstills of 150 ms and 6 of 3 s |
| How long does a player need for a block, while the mixer breaks? | At most 0.05 ms of the 5.3 ms that it has, and never late |

**Twelve whole sets of two hours,** played in real time with `set.py` on GitHub: two rounds of three on Linux and three on Linux ARM. In four of them nothing failed, in four something at any moment, and in four at the worst moments. All twelve were played to their end, and no program ended or stood still by itself. After each failure we looked at two times: how soon the mixer said what was missing, and how soon everything was there again once it was repaired.

| What failed | How often | The mixer said it after: middle, longest | Everything was there again after: middle, longest |
|---|---|---|---|
| A player crashes | 96 | 0.03 s, 0.05 s | 0.09 s, 0.10 s |
| A player freezes | 50 | 0.11 s, 0.12 s | 0.02 s, 0.04 s |
| The cable of a player | 66 | 0.03 s, 0.04 s | 0.05 s, 0.08 s |
| The card is gone, and its driver says so | 18 | 0.01 s, 0.02 s | 0.04 s, 0.08 s |
| The card only stops asking | 19 | 0.21 s, 0.22 s | 0.03 s, 0.10 s |
| The mixer crashes | 21 | nobody is there to say it | 0.05 s, 0.09 s |
| The mixer freezes | 20 | nobody is there to say it | 0.04 s, 0.10 s |
| Nobody hears the hands | 16 | the music plays on | 0.03 s, 0.04 s |
| A stick 19, the full disk 13, a busy computer 13 | 45 | nothing is lost. A busy computer makes gaps | |

| Question | Measured |
|---|---|
| Does the other player lose anything? | Nothing in all twelve sets |
| Does anything get out behind closed sliders? | Exactly 0, in 704 minutes for A and 673 for B |
| Is every number of the card the same when it is calculated again? | Yes, in every bit: 32.3 million blocks, 24 hours |
| How much of a processor do they need? | A player 0.8 to 2.5%, the mixer 5 to 9% |
| How much memory does the mixer need? | 5.0 MB at most, and no more at the end than after a quarter of an hour |
| How often did the shared computer cost the card a block, when nothing was planned? | 60 times in four sets of two hours. Each time a thread of the mixer had waited for a processor, or one of our small processes was woken up late. A block lasts 2.7 ms |
| What if the disk is full? | The mixer plays on. An older version ended at its next line. A player plays to its end and then says that its report is lost. Only one that is started when there is no room for a new file refuses to start |

**In calculated time, 56 more sets of two hours** were right too: 111 hours with 2,186 failures, seven kinds of plans, eight numbers each. The other player never lost anything. The room was silent for 44 minutes of the 111 hours, and each of those silences follows a failure of the plan.

**What a DJ hears:**

| What fails | In the room | After the repair |
|---|---|---|
| A player crashes | Its song stops. The other song plays on | It is paused at the beginning of its track. Somebody has to press Play |
| A player freezes | The same | It goes on where it stopped, so it isn't on the beat any more |
| The cable of a player | The same | It comes back at the place where it would be by now, still on the beat |
| The mixer crashes or freezes, or its card is gone | Silence. Both decks run on | Both come back where they are by then, as loud as the sliders say |
| Nobody hears the hands | The music plays on, and no knob does anything | The sound follows the knobs again |
| A stick, or the disk with the logs | Nothing. No new song can be loaded without the stick | |

**How a real player is compared with the calculated one.** `sets replay` plays the life of each player again in calculated time, and compares every number that it sent. Which numbers those are depends on the script and on four things of real time:

- How late its thread woke up for the first block. All presses count the same few frames earlier then. When it was more than 1 ms, the player measures it again after a second in which every block was in time ([rule 2 of the engine](../engine/SPEC.md)). From then on the presses count by the new number.
- Which blocks it left out. A press right at such a hole counts later, until four blocks in a row agree about the new time.
- When a press or a hand on the wheel was read too late, because no processor was free.
- When a song that is loaded while another one plays has come from the stick. Until then the other one plays on.

The first two can be seen in what it sent. The others are found by trying, and then every number has to be the same again. A press may only be late when a hole or a standstill was seen right there, and a song by 2 s at most, because its stick may be slow. All of this is told with its number. A difference that nothing explains is a `NO`. `?` says which life couldn't be compared, or from when on: nothing of it came, or the computer left out blocks again and again.

Six faults were planted to see whether the demonstration finds them, and it found all of them: a player that waits for the mixer, a player that loses one block in 1,000, a mixer that doesn't ask for its controls, a cable of A that takes B along, a closed slider that is a little open, and one changed bit. At first it missed the third one. That is why the mixer now also freezes for only 0.15 s.

## Limits

- **No real cable, card, stick or box.** All three programs share one computer. When that stops, everything stops. Two boxes each have their own clock, their own supply and a real cable, and nothing of that was tried.
- **What a calculated set can't show:** a real sound card and its driver, a processor that is too slow, and two threads that do something at the very same moment. Its cable, card and hands are written again, so it is wrong where those copies are wrong.
- **EQ, filter, effects and limiter are only compared with the mixer's own code.** With the knobs in the middle and no effect, a second calculation follows [the rules](../mixer/SPEC.md) without that code: the volume, the sides, the delay and the sum are right to one millionth. That was a fifth of the time. A mistake in an effect that is the same in both isn't found here, only by [the measurements of the mixer](../mixer/SPEC.md#how-we-measure).
- **How it sounds is judged by nobody.** The checks look for silence, gaps, leaks and wrong numbers.
- **What a failure hides:** a mistake that only comes together with a planned failure and is over within a second can be taken for a part of that failure. The sound of the other player is compared all the time, also then.
- **While nobody hears the hands, nobody asks the mixer either.** What breaks and is repaired in that time is judged by what the mixer has counted: one failure explains one gap of its own player, and no more.
- **After a crash, a player starts at the beginning of its track,** paused. It doesn't know where it was.
- **A player that is frozen keeps its input.** A second one that is started in its place has to wait until the frozen one is ended.
- **The mixer comes back as loud as the sliders say.** It asks nobody first.
- **When the whole computer sleeps,** the mixer doesn't notice it, and doesn't ask for its controls.
- **A computer that is very busy can cause a `NO`.** Then a program really was late, but not because of another one of the three. The line says for how long.
- **An input stays with its player.** Nothing here can swap A and B.

## What chapter 11 still has to test

| With real boxes | Because here |
|---|---|
| Two hours without a gap, with two players, the mixer and its sound card | the sound card is a pretend one, and everything runs on one computer |
| Pull the plug of one player while the other one plays, and put it back | a crash only ends a program. A real box may share its supply and its ground with the others, and it needs time to start |
| Pull each cable while it plays, and put it back with the slider up | a program knows that its cable is gone. An analogue audio cable says nothing: its input becomes silent, perhaps with a loud click |
| Take the sound card out for a second, and for a minute | only our own idea of a driver was asked |
| Measure how far the real clocks are apart, cold and after two hours | they are only calculated: 100 millionths apart, and 300 at most |
| Watch the temperature and the speed of each processor for two hours | nothing gets hot, and a processor that gets slower was not tried |
| Pull a real stick while a song loads, and while the next one is chosen | a folder only gets another name |
| Cut the power while a player writes on its card | only a full disk was tried |
| Freeze the whole computer of a box | only a program was frozen. When the computer stops, nothing here starts it again |
| Listen | no check hears whether it sounds good |
