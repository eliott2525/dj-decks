# Roadmap

From nothing to a finished set of decks: two players and a mixer that play without a laptop. There are 5 stages and 14 chapters. We go in order, and a chapter ends when its test passes.

[STATE.md](STATE.md) says which chapter we are in.

## Stage 1: The software

We build it on a Mac because mistakes are cheap to fix there. In chapter 5 the program that plays music moves into the real player. One small app stays on the Mac: the one that prepares your tracks.

| Chapter | You need to know | We do | Finished when |
|---|---|---|---|
| 1. What the deck does | What each box does during a transition | List the functions that really get used | We agree on a one-page list for version 1 |
| 2. The sound engine | How a file becomes sound | Play, jump, cue, loops, tempo | You play for 30 minutes from the keyboard with no glitch |
| 3. The music library | BPM, beat grid, waveform | Analyse tracks in a small Mac app, then read and search them from a USB stick | You find any of your tracks fast, and the grid lands on the kick |
| 4. The screen | What you need to see while playing | Design the waveform and search screens | You search during a track and get back to the waveform in one move |

**You end up with:** a complete software player.

## Stage 2: One real player

It will be ugly. That's fine, because it will change a lot.

| Chapter | You need to know | We do | Finished when |
|---|---|---|---|
| 5. Onto the Raspberry Pi | Linux, sound cards, delay | Connect the Pi, a sound card and a screen | Sound starts within 0.5 s, the full track loads within 2 s, and it plays for 2 hours without a cut |
| 6. Buttons and sliders | Basic wiring, and how a press reaches the music | Connect Play, Cue, tempo and search | No press is ever missed |
| 7. The wheel | Rotation, touch, weight | Buy, salvage or build one | You can line up a kick and correct a drift by hand |
| 8. The layout | Reach and spacing | Test layouts on paper, then build a rough box | You use it for a week and list what annoys you |

**You end up with:** a player you can touch and use.

## Stage 3: The mixer

| Chapter | You need to know | We do | Finished when |
|---|---|---|---|
| 9. The mixer software | Volume, EQ, headphones and room | Mix two tracks on the Mac | You hear the next track in the headphones and it never leaks into the room |
| 10. The mixer box | Audio cables, inputs and outputs | Choose its computer and connections, add faders and knobs | You mix your player with another source, and unplugging one leaves the other playing |

**You end up with:** a rough mixer that works.

## Stage 4: The full setup

| Chapter | You need to know | We do | Finished when |
|---|---|---|---|
| 11. The second player | What happens when something fails | Build the improved copy | You play a 2-hour set without a laptop, and one player failing doesn't stop the other |

**You end up with:** a setup you can really DJ on.

## Stage 5: The finished object

| Chapter | You need to know | We do | Finished when |
|---|---|---|---|
| 12. Clean electronics | Circuit boards, power, heat | Replace the loose wires | No hum, no overheating, and it still works after being moved |
| 13. The case | 3D design, working with aluminium | Print a plastic test case, then order the metal one | Everything fits in plastic first |
| 14. Final assembly | How to assemble and repair it | Build all three boxes | The 2-hour set and the failure tests pass again on the finished decks |

**You end up with:** the full deck in front of you, playing music.
