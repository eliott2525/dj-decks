# Onto the Raspberry Pi

**How can the player start before the whole song has loaded?** Our player only needs the first second of music to start. As soon as that part is ready, [the player can start](../../engine/play/README.md#how-soon-a-song-can-play) while it reads the rest.

![Two deadlines from choosing a track. Sound within half a second and the full track within two seconds.](timing.svg)

## First sound

The Pi runs the player. A USB stick carries the music. A sound card turns the samples from the player into an electrical signal for the speakers. The operating system, Linux, tells the player when the stick and card are available.

## First run

The first player used the [existing Pi 5](../../DECISIONS.md#pi-first) with its cooler and [backed-up 128 GB card](../../DECISIONS.md#pi-storage). The installed build was [82c730cb](https://github.com/eliott2525/dj-decks/commit/82c730cb). The SSD stayed untouched.

| Trial | Observation | What remains to test |
|---|---|---|
| Local files | Three tracks loaded, played and paused silently from microSD. | Play from a prepared USB music stick. |
| [Mac screen and keyboard](../../DECISIONS.md#pi-preview) | The Wi-Fi preview delivered 48 frames in five seconds. Voltage dipped twice during the session. | Resolve the warnings and test the actual panel. Preview speed says little about local drawing speed. |
| [Mac speakers](../../DECISIONS.md#pi-relay) | In a separate 60-second run, the Pi produced 11,250 audio blocks with zero late. Sound reached the Mac over Wi-Fi. | Measure the player's own audio output. |
| USB audio | The available adapter failed to identify on all four ports. | Try the adapter on the Mac to narrow down the fault. |

## Next run

The [trial order](../../DECISIONS.md#pi-order) starts with the screen, then the music stick. The [Mac preview](../../DECISIONS.md#pi-preview) covers that first step. We can try a stick before choosing a touchscreen or finishing the standalone power and audio tests.

1. The two voltage dips warrant an early check on the existing setup. One available charger lists 3 A at 5 V. We don't know which supply was connected during the preview or what caused the dips. Look for an available 5 A Pi supply and repeat the [Pi checks](../../engine/pi/README.md#the-first-start). Resolve the warnings before adding a powered display.
2. Keep the installed system. Use the Mac as the screen and keyboard. Insert a separate [music stick](../../library/SPEC.md) with the exported `DECKS` folder. Try Browse, Play and Cue.
3. Check touch on the actual panel when available. Identify the local sound card, complete power and output checks before listening and test [automatic start](../../engine/pi/startup/README.md#put-it-on-the-pi). Record the installed revision, startup time, load time and any interruptions.

## The decision and the test

The [display resolution](../../DECISIONS.md#panel-resolution) is settled. The exact panel and audio interface remain open. The first run covers only part of the test.

**Chapter test**. Sound starts within 0.5 seconds, the full track loads within 2 seconds, and playback continues for 2 hours without a cut.
