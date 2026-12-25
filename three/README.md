# Three programs: two players and a mixer

**Each player and the mixer is a program of its own. When one of them ends, the other two go on, and it can start again beside them.**

![Two players and the mixer, and what goes from one to the other](connections.svg)

Nothing is played. The sticks hold numbers in place of music, and the sound card is a pretend one. It runs on Linux and needs Rust and Python, and nothing else. A test on one computer can't replace the two hours on two real players that end [chapter 11](../ROADMAP.md).

## Try it

```sh
python3 three/run.py
```

This builds the three programs, starts them, breaks them one after the other and repairs them again, in 40 seconds. Then it compares every number that went into the mixer and came out. Each line says `yes` or `NO `, and the program ends with 1 when there is a `NO `.

To break them yourself:

```sh
python3 three/run.py --hands
```

Type `a play` and `b play`, then `crash a`, `look`, `start a` and `quit`. `freeze` and `thaw` make a program stand still and go on. `--no-build` starts at once when the programs are built already.

## What it breaks

| What happens | What must be true |
|---|---|
| Player A crashes with its slider up, and starts again | B loses not one frame, has no gap, and is heard from the place where it is. The mixer says who is gone |
| The cable of A comes out for 1.5 s | The deck of A goes on. Its sound comes back at the place where A is by then |
| Player B crashes and starts again | The same for A |
| A crashes and starts again behind a closed slider, without Cue | The room and the headphones are exactly 0 all the time |
| The mixer freezes for 3 s, and then four times for 0.15 s. Both sliders are pulled down each time | Both decks go on. Not one number gets out when the mixer wakes up |
| The mixer crashes. Both sliders are pulled down before it starts again | Both decks go on. Not one number gets out until a slider goes up |

**How it knows.** Each frame of a track holds a number that says which track it is and which place. So a frame that is missing, changed, twice or from the other player can't hide. What the mixer plays is compared with what the player sent, moved by the time that the mixer needs. [`test_look.py`](test_look.py) gives these checks recordings with one known fault each.

## What goes from one to the other

- **Each player has a socket of its own,** a file in a folder that only you can open. No network is used. Only sound goes through it, and only from the player to the mixer.
- **A player waits for nobody.** The thread that makes its sound only puts it into a ring in memory. A second thread offers it to the system. When the mixer doesn't read, there is room for about 40 ms. After that, whole blocks are thrown away and counted, and the deck runs on.
- **Each block says which frame it begins with.** So the mixer knows when some are missing, and starts that input again. It never puts two pieces together that don't belong together.
- **The player looks for the mixer** every 50 ms, for as long as it isn't there. The mixer looks for nobody.
- **The outputs stay closed until the mixer knows where your hands are** ([rule 117](../mixer/SPEC.md)). It asks after its start, and after it stood still for more than 100 ms. The sliders and buttons come through a third socket, and whoever connected last has them.

`deck-play` counts in its report [what the mixer got, and what it didn't](../engine/play/README.md#report). `deck-mixer --help` lists what the mixer can do.

## What was measured

MEASURED

## Limits

- **No real cable, card, stick or box.** All three programs share one computer. When that stops, everything stops. Two boxes each have their own clock, their own supply and a real cable, and nothing of that was tried.
- **Two hours without a gap are still to be played.** The longest run here lasts 40 seconds.
- **After a crash, a player starts at the beginning of its track,** paused. It doesn't know where it was.
- **A player that is frozen keeps its input.** A second one that is started in its place has to wait until the frozen one is ended.
- **The mixer comes back as loud as the sliders say.** It asks nobody first.
- **When the whole computer sleeps,** the mixer doesn't notice it, and doesn't ask for its controls.
- **A computer that is very busy can cause a `NO `.** Then a program really was late, but not because of another one of the three. The line says for how long.
- **An input stays with its player.** Nothing here can swap A and B.
