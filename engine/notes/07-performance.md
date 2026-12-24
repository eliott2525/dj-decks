# Performance and playing without a window: Mixxx, OpenDeck and the Raspberry Pi 5

Sources: Mixxx [`1a41440`](https://github.com/mixxxdj/mixxx/tree/1a4144019433aff4faf1cf75f41de92ce0b79ee7) (C++, GPL-2.0-or-later), OpenDeck [`38a68a0`](https://github.com/audiodestrukt/freedj-3000/tree/38a68a09ee287a26723c95d5d0adee05d4261b75) (Rust, GPL-2.0-or-later), the library [cpal 0.18.2](https://github.com/RustAudio/cpal/tree/e1612d5d98152f8dc2a62e1b51ef7cbf4f7f26b7), and public documents about the Raspberry Pi 5. Ideas only, in plain words.

Two models read, both Opus 5.6: one Mixxx, one OpenDeck and the Pi. A third wrote this note and checked ten of their claims again in the source. Nobody ran the programs, and nobody touched a Pi. "By reading" means a conclusion from the code, "calculated" a small calculation of our own. This note prepares step 6. What we chose and measured is in the [chapter 2 report](../../chapters/02-the-sound-engine/README.md).

## Summary

- **The slowest block decides.** Neither program shows it. Mixxx shows an average, OpenDeck the time per thread.
- **Three things can go wrong, and each needs its own count:** we calculate too long, Linux wakes us too late, the card runs out.
- **Allowed isn't the same as granted.** A program must say which priority it really got.
- **Nobody measured the build settings.** OpenDeck uses thin LTO and one unit of code, and we found no number for what they bring.
- **NEON needs no switch.** Every 64-bit ARM program made by Rust may use it. Whether a loop really does is only visible in the instructions.
- **A processor with time to spare proves little.** OpenDeck lost sound every 200 ms on a Pi that wasn't busy, because two sizes didn't fit.

## 1. The thread that makes the sound

| | Mixxx | OpenDeck |
|---|---|---|
| Real-time priority | [Asks through PortAudio](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/soundio/sounddeviceportaudio.cpp#L412-L417) and doesn't look at the answer | [20 for its own thread](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L1994), [30 for the card's](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio_cpal.rs#L481). If refused, it [says so in its log](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L86-L101) |
| What the owner sees | "Enabled" when [the user's limit is 82 or more](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/util/rlimit.cpp#L9-L36). That is permission, not the state of the thread. The state is [only in the log](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/soundio/sounddeviceportaudio.cpp#L1080-L1088) | Only the log |
| Memory kept in RAM | No. A tester counted [16 page faults](https://github.com/mixxxdj/mixxx/issues/17617) at the first use of one buffer, none when it was written to before | [All of it](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/audio.rs#L103-L126), at the start |
| Very small numbers, which are slow on many processors | A switch of the processor, [for each thread, on Intel and ARM](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/soundio/sounddeviceportaudio.cpp#L1099-L1158) | Set to 0 in the parts that need it |
| Decoding | A thread of its own. On Linux its lower priority [has no effect](https://github.com/mixxxdj/mixxx/issues/8687) | Low priority ([15 of 19](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/lib.rs#L5800-L5819)), because decoding once starved the sound |
| Speed of the processor's clock | Only [advice](https://github.com/mixxxdj/mixxx/wiki/Adjusting-Audio-Latency) | Not set |

- **For us:** ask for the priority, read back what we got, and print it. Write to every buffer before the first block. Read the clock setting and warn, without changing it.
- **The switch for small numbers stays off.** Rust forbids changing it on Intel ([source](https://github.com/rust-lang/rust/blob/cb66036c61403d002f3e093b9952d660eab7892c/library/stdarch/crates/core_arch/src/x86/sse.rs#L1542-L1546)). Our engine already sets such numbers to 0 in its own calculations, which gives the same sound on every processor.

## 2. Counting what is late

- **Mixxx's count of dropouts is a minimum.** It goes up [at most once in 500 ms](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/soundio/soundmanager.cpp#L695-L713), however many there were.
- **Its load meter is an average** [over about 33 ms](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/soundio/sounddeviceportaudio.cpp#L1291-L1305). One block at 150% of its time among six at 20% shows as 39% (calculated).
- **Silence because the track isn't decoded** isn't counted in Mixxx (by reading). The card noticed nothing.
- **OpenDeck counts missing sound, and not the card's own complaints.** Once the card complained [13 times in 16 seconds](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/CHANGELOG.md#L200-L203), and its own count stayed at zero.
- **Measuring can disturb.** The first use of a timer in Mixxx [reserves memory and takes a lock](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/util/statsmanager.cpp#L171-L180), also on the thread that makes the sound (by reading).
- **For us:** each block against its own deadline, the slowest one kept exactly, all storage reserved before. Four counts next to each other: late blocks, late wakes, complaints of the card, sound that wasn't decoded.

## 3. Several numbers in one instruction (SIMD)

- **Mixxx writes plain loops and lets the compiler do it.** Its comments say ["loop vectorized"](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/util/sample.cpp#L15-L22), checked years ago with one compiler on Intel. On ARM one of these loops [wasn't](https://github.com/mixxxdj/mixxx/pull/17526), and a version written by hand was about 6 times faster.
- **`-ffast-math`** is on in Mixxx and in the key lock libraries of OpenDeck. It lets the compiler change the order of additions, so the sound can change with the compiler. Mixxx still has [open faults](https://github.com/mixxxdj/mixxx/issues/13780) from it.
- **For us:** plain loops too, but look at the instructions on both processors. Every change must give the same bits, so that all our sound checks stay valid.
- **`a * b + c` in one instruction** exists on ARM and on newer Intel. Rust uses it only for `mul_add`, which rounds once. On a normal Intel build that is a slow function call. So it costs time there, and changing it changes the last bit.

## 4. The expensive moments

- **The block after a jump.** Mixxx plays the old place [for one more block](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/enginebuffer.cpp#L471-L500), starts the key lock again and plays the new place, all in one block. With the best key lock and blocks of 5 ms, a user [hears dropouts](https://github.com/mixxxdj/mixxx/issues/13101) at each cue.
- **Key lock works in lumps** (by reading). Some blocks calculate a transform, the others almost nothing. An average hides that.
- **Help from other threads is a trap.** Mixxx can [share the key lock between threads](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/engine/bufferscalers/rubberbandwrapper.cpp#L209-L233). The sound then waits for threads without real-time priority (by reading).
- **OpenDeck's three key locks** cost [1, 1/6 and 1/35](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/docs/reference/pi-zero-2-feasibility.md#L192-L195) of each other. The best one takes about 72% of a core on a Pi 4. Its cheapest one can double a drum.
- **For us:** jumps, tiny loops, a nudge with key lock and a scratch are measured as groups of their own. We keep one thread for the sound.

## 5. Build settings

- **OpenDeck** builds with [thin LTO and `codegen-units = 1`](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/Cargo.toml#L116-L125), and for any 64-bit ARM processor, so one file runs on every Pi. LTO lets the compiler work across our separate parts of the program. One unit lets it see all of one part at once.
- **A program made for the Pi 5's processor** (`target-cpu=cortex-a76`) gets no wider SIMD. Only the order of the instructions can improve.
- **Symphonia's faster transform** (`opt-simd`) is off in our build, because we switch off everything we don't use. In the source of the version we use, only AAC needs that transform. MP3 has its own.

## 6. A player without a window

- **Neither has one.** [Mixxx](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/util/cmdlineargs.cpp#L401-L405) and OpenDeck always open their window.
- **Mixxx can run on the computer's clock** [without a sound card](https://github.com/mixxxdj/mixxx/blob/1a4144019433aff4faf1cf75f41de92ce0b79ee7/src/soundio/sounddevicenetwork.cpp#L104-L121). **OpenDeck reads [timed actions](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/devscript.rs#L1-L37)** from a text. We take both ideas.
- **A terminal doesn't say when a key is released,** so Cue can't be held. OpenDeck can read the [keyboard itself](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/crates/app/src/evdev_keys.rs#L60-L68). Linux tells the release there, although OpenDeck doesn't use it.

[deck-play](../play/README.md) is our version.

## 7. The Raspberry Pi 5

- **Processor:** four Cortex-A76 cores of up to 2.4 GHz ([Raspberry Pi](https://github.com/raspberrypi/documentation/blob/691dd2728542b8fe9942d92e195616a04547ee27/documentation/asciidoc/computers/processors/bcm2712.adoc)). They work on 4 of our numbers at once.
- **Heat:** without a cooler and with every core busy, OpenDeck measured [89 °C, a clock that fell to 1.5 GHz, and 20% less speed](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/docs/reference/raspberry-pi.md#L215-L220). The cores slow down [from 80 °C on](https://github.com/raspberrypi/documentation/blob/691dd2728542b8fe9942d92e195616a04547ee27/documentation/asciidoc/computers/raspberry-pi/frequency-management.adoc).
- **Clock:** by default Linux lowers it when there is little to do (`ondemand`). A faster version can then look as slow as the old one. So compare with `performance`, and try `ondemand` once afterwards.
- **Real-time priority** isn't given to a normal user. A [file with limits](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/deploy/pi/rt-audio/99-opendeck-audio.conf) for the group `audio` gives it.
- **Sound:** a Pi 5 has no headphone jack, so it needs a USB card or HDMI. One USB card [loses 6 frames about every 5 seconds](https://github.com/raspberrypi/linux/issues/7731) when it keeps only 128 frames ready, and reports nothing. With 192 or more it is exact.
- **The card asks for exactly one block each time** with cpal 0.18.2, and keeps [two ready](https://github.com/RustAudio/cpal/blob/e1612d5d98152f8dc2a62e1b51ef7cbf4f7f26b7/src/host/alsa/mod.rs#L1605-L1657). After a late wake it asks twice in a row. When it ran out, it [says so once](https://github.com/RustAudio/cpal/blob/e1612d5d98152f8dc2a62e1b51ef7cbf4f7f26b7/src/host/alsa/mod.rs#L1004-L1014) and doesn't say how long the hole was.
- **OpenDeck's dropout.** The card wanted blocks of 1,103 frames. Woken late, it asked for two at once, 2,206 frames. The store of ready sound was sized for less, so 116 frames were silent [every 200 ms](https://github.com/audiodestrukt/freedj-3000/blob/38a68a09ee287a26723c95d5d0adee05d4261b75/docs/bugfixes/pi-usb-audio-dropouts.md#L34-L60).

**A fair comparison** uses the same board, cooler, power supply, card, track and script. The order is old, new, old, new, each time from the same temperature. Before and after: temperature, clock, and whether the Pi slowed itself down (`vcgencmd get_throttled`).

## What we still don't know

- How slow very small numbers are on this processor. Measure it on the Pi.
- Whether the USB fault above also happens with other cards.
- The reports about Mixxx on a Pi are opinions of users. None gives the time of a block.
