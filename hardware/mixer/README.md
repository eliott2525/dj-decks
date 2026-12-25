# The first mixer on a table: sockets, cables and parts

**Which parts and cables let one player stop while the other one goes on, in the room and in the headphones?**

A sound card with four ways in and four ways out, on a computer of its own, and a pair of red and white cables from each player. The card counts with one clock for all eight. When a player goes, two of its inputs become silent, and nothing waits for them [expected].

This is a study for [chapter 10](../../ROADMAP.md), made ahead of time. **It is a proposal. Nothing is bought, wired or tried, and nothing here is decided.** Prices and stock are of 24 December 2026.

> **Use this for planning only. There is no listening test here.** An earlier version had steps with headphones and speakers. They are taken back: they set the volume by ear, with a quiet tone, and the next sound could have been very loud. What has to be measured first, with nothing plugged in that can sound, is [below](#before-anybody-listens).

## In short

- **To begin with: a [Behringer UMC404HD](https://www.behringer.com/en/products/0805-AAT), €95.** It is the cheapest one that we found in stock that has four ways in and four ways out, and whose headphones socket can play something else than the room.
- **The first try costs €111.05.** It borrows the Raspberry Pi and the small test sound card of the first player. A Mac with that card plays player A, and a phone is the other source. With a computer of its own, the mixer costs €304.55.
- **It can't start yet.** The part of the program that takes live sound exists, and was tested with a pretend card. Still missing: opening the real card, a test tone on one output, and a log. Then [ten checks](#before-anybody-listens) come first, without headphones and without speakers. And after them, a listening test still needs eight things that we don't have.
- **Two switches on that card can spoil the cue.** With `MIX` in the middle, the `MAIN OUT` sockets play the raw inputs too, so the next track would leak into the room. So the room uses the `PLAYBACK OUTPUTS A`. Nobody has tried whether those stay clean. With `MONITOR` on A, the headphones only repeat the room. The program can't see either switch.
- **A network cable for each player is the digital way.** It is quicker, and gives no hum between the boxes [expected]. But each player then has a clock of its own that the mixer must correct, and nothing sends the sound over a network yet. Keep it for later.
- **The analogue way's weak side is the delay.** About 15 ms more between a press and the sound [calculated, needs hardware].

![The sockets and the seven numbered cables](connections.svg)

*A map of the final wiring. The numbers are the names of the cables. They are no order in which to plug them.*

## The numbers of the mixer

The program of the mixer doesn't know sockets. It knows numbers. This is the list for [its adapter](channels.json):

<!-- inputs -->

| In | What | Socket on the card |
| --- | --- | --- |
| 1 | Player A, left | INPUT 1 |
| 2 | Player A, right | INPUT 2 |
| 3 | Player B, left | INPUT 3 |
| 4 | Player B, right | INPUT 4 |

<!-- /inputs -->

<!-- outputs -->

| Out | What | Socket on the card |
| --- | --- | --- |
| 1 | Room, left | PLAYBACK OUTPUTS A, 1/L (white) |
| 2 | Room, right | PLAYBACK OUTPUTS A, 2/R (red) |
| 3 | Headphones, left | PHONES, left ear, with MONITOR on B |
| 4 | Headphones, right | PHONES, right ear, with MONITOR on B |

<!-- /outputs -->

The outputs have the same order as in the Mix view of the Mac app.

## Way 1: red and white cables

The player turns its numbers into a voltage. The cable carries the voltage. The card of the mixer measures it 48,000 times per second, with its own clock. So the clock of the player stays in the player.

<!-- cables of way 1 -->

| No. | Cable | From | To | Carries |
| --- | --- | --- | --- | --- |
| 1 | Power of the computer | One power strip (wall plug) | Computer of the mixer: USB-C, for power only (USB-C) | power |
| 2 | Power of the sound card | One power strip (wall plug) | Sound card: DC IN (round power plug) | power |
| 3 | Sound card to computer | Sound card: USB (USB-B) | Computer of the mixer: USB 2, lower (USB-A) | sound, as numbers |
| 4 | Headphones | Sound card: PHONES (jack 6.3 mm) | Your headphones (their own cable) | sound, as a voltage |
| 5 | Room | Sound card: PLAYBACK OUTPUTS A, 1/L and PLAYBACK OUTPUTS A, 2/R (2 x RCA) | Speakers with their own power: check what your speakers have (2 x RCA) | sound, as a voltage |
| 6 | Player A | Player A: white, left and red, right (2 x RCA) | Sound card: INPUT 1 and INPUT 2 (2 x jack 6.3 mm) | sound, as a voltage |
| 7 | Source B | Another source: headphones socket (small jack 3.5 mm) | Sound card: INPUT 3 and INPUT 4 (2 x jack 6.3 mm) | sound, as a voltage |

<!-- /cables of way 1 -->

Cable 7 is for a phone. A second player gets the same cable as player A, into inputs 3 and 4.

**In the first try, player A is a Mac** with the test sound card of the first player, a Behringer UM2. Its outputs are the same red and white sockets. To "switch player A off", pull the USB cable out of the UM2.

**From player A to the room:** its white socket, cable 6, `INPUT 1`, the card's clock, cable 3 as input 1, the mix, cable 3 as output 1, `PLAYBACK OUTPUTS A 1/L`, cable 5, the left speaker. The red side takes `INPUT 2`, output 2 and `2/R`.

**From player B to the headphones:** cable 7, `INPUT 3` and `4`, the card's clock, cable 3, the mix with Cue on B, outputs 3 and 4, the `MONITOR` switch on B, `PHONES`, cable 4.

### What goes on when something goes away

<!-- losses of way 1 -->

| Taken away | The room still gets | The headphones can still get |
| --- | --- | --- |
| Cable 1: Power of the computer | nothing | nothing |
| Cable 2: Power of the sound card | not known | not known |
| Cable 3: Sound card to computer | nothing | nothing |
| Cable 4: Headphones | A and B | nothing |
| Cable 5: Room | nothing | A and B |
| Cable 6: Player A | B | B |
| Cable 7: Source B | A | A |
| One power strip | nothing | nothing |
| Computer of the mixer (Raspberry Pi 5) | nothing | nothing |
| Sound card (Behringer UMC404HD) | nothing | nothing |
| Player A | B | B |
| Another source: a phone, later player B | A | A |

<!-- /losses of way 1 -->

The headphones get a track only while its Cue button is on. The list shows what can still arrive when one thing is missing. In the room, both players share one limiter. So the volume of B can change a little there when A goes.

- **Nothing of A is in the way of B.** They share no cable, and each one has a supply or a battery of its own. That is a rule of this plan: never one charger for both.
- **The mixer only notices silence.** The card measures nothing, or a little noise from an open cable. After 5 seconds the program says that nothing comes in on inputs 1 and 2, and names the possible reasons. A pause looks the same. When A comes back, nothing has to be repaired [expected]. Many phones pause when their own socket gets empty.
- **One warning.** An owner of the smaller sister card, the UMC204HD, [writes](https://discourse.ardour.org/t/behringer-umc204hd-and-umc404hd/104756) that it sometimes disappears from Linux when they plug something in or out, "but it's very rare". If our card did that, both players would stop. The program would say that the card is gone, and count it. The checks 9 and 10 look for it.
- **After such a loss, the mix plays again by itself,** 40 ms after the card is back, as loud as before. Somebody may hold the headphones or a plug just then. Whether it should wait for a press is open.
- **Cable 2:** the maker names two sources of power for this card, its supply and the USB cable. An [owner](https://discourse.ardour.org/t/behringer-umc204hd-and-umc404hd/104756) runs it from USB alone. So nobody knows yet if the sound stops when only cable 2 comes out.
- **The mixer itself is the one thing that must not fail.** Its computer, its card, their supplies and cable 3 carry both players. That is so on every mixer.
- **Not known:** how loud the click is when a plug comes out while its slider is up, and whether an open cable hums. With a pretend cable, the click was only 8 to 11 dB below the note. The limiter of the mixer holds what leaves it at -1 dB, and a click below that is still a click. Close the slider first, as on any mixer.

## The card, socket by socket

From the maker's [page](https://www.behringer.com/en/products/0805-AAT) and [guide](https://cdn-media.empowertribe.com/22c46831a036466488c3ddb886985b41/QSG_BE_0805-AAT_U-PHORIA-Series_WW.pdf), points 3, 4, 6, 7, 8, 15, 21 and 24.

- **In:** four sockets that take a large jack or an XLR plug. On `LINE` they take up to +20 dBu. The maker doesn't say for which place of `GAIN`, or whether `PAD` must be pressed for it. The test sound card of the player gives [0 dBu](https://www.behringer.com/en/products/0805-AAL?tab=specifications) at most, and the later one [2 V](https://www.raspberrypi.com/products/dac-plus/), which is +8.2 dBu [calculated]. Both are below it. On `INST` the limit is -3 dBu, and both are above it.
- **Each input has its own GAIN knob,** without a click in the middle. Left and right of one player are two knobs. So the plan leaves all four at their lowest end, where a hand can feel the stop. The program makes left and right equal, with a factor for each of the four numbers.
- **Out:** `PLAYBACK OUTPUTS A` play outputs 1 and 2, `B` play 3 and 4. Each one has an RCA socket and a jack. They give +3 dBu at most, which is 1.1 V.
- **How loud `PHONES` can be, nobody has told us.** The maker prints one number for all outputs, and doesn't say whether it counts for headphones. So no place of the `PHONES` knob can be called safe.
- **The headphones:** the guide says that the `MONITOR A/B` switch gives them outputs 3 and 4 "when engaged". The maker's page names this "monitor A/B for cueing".
- **`+48 V`** is for microphones. It must stay off.
- **The volume of the room:** the guide gives the knob `MAIN OUT` an effect on the `MAIN OUT` sockets only. So the volume of the room is set in the program or on the speakers.
- **`PAD` and `STEREO/MONO`** must not be pressed. `PAD` makes one input quieter, so one side of a player would be too soft. The maker doesn't say by how much.
- **Power:** its own supply is in the box. That way the card doesn't count on the USB power of the computer.

### The headphones socket, on any card

Four ways out are not enough. The headphones socket must be able to play 3 and 4. On a card where it only repeats 1 and 2, a small headphones amplifier on outputs 3 and 4 does the job, for example a [Behringer HA400](https://www.thomann.fr/behringer_ha400.htm) (€15.90), with a cable from two plugs to one stereo jack. On a card with two ways out there is no way: the room and the headphones are the same sound.

The program can't see which sound a socket plays. The card can measure it, when a cable goes from the socket back into its own inputs. The [checks](#before-anybody-listens) do that.

### Linux

- Behringer names only macOS and Windows. On a Mac the card needs no driver, so it speaks the common language of USB sound cards, and Linux knows that language.
- The Linux of the Raspberry Pi has an entry [for this card by name](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/sound/usb/quirks.c) (`1397:0509`). It ties the outputs to the pace of the inputs. **For the program:** in and out must use the same block and the same number of blocks ([`pcm.c`, `hw_rule_period_size_implicit_fb` and `hw_rule_periods_implicit_fb`](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/sound/usb/pcm.c)). That is also why one clock counts for all eight [read in the code].
- [One owner tested it on a PC with Linux in 2020](https://discourse.ardour.org/t/behringer-umc204hd-and-umc404hd/104756). Linux showed 4 ways in and 4 ways out, at 48,000 too. The card played a piano program for about an hour without a gap, with three blocks of 64 at 44,100. Two blocks of 64 sometimes had gaps. That test didn't record four inputs. The sister card was gone once after a restart, until its USB cable was pulled out and put back.
- **For the program:** open the card itself. The [ready-made profile](https://github.com/alsa-project/alsa-ucm-conf/blob/master/ucm2/USB-Audio/Behringer/UMC404HD-HiFi.conf) that many Linux programs use splits it into two stereo outputs and four single inputs. Linux also has volume controls for this card, for the outputs and for the inputs. Nobody has looked at what they do. Their places must be written down once, and then stay.
- **Nobody that we found used it on a Raspberry Pi 5.** That needs the first try.

## Way 2: a network cable for each player

The player sends its numbers over a network cable. Every Raspberry Pi 5 has [a network socket](https://www.raspberrypi.com/products/raspberry-pi-5/), but the mixer needs two, so a small switch joins the cables.

<!-- cables of way 2 -->

| No. | Cable | From | To | Carries |
| --- | --- | --- | --- | --- |
| 1 | Power of the computer | One power strip (wall plug) | Computer of the mixer: USB-C, for power only (USB-C) | power |
| 2 | Power of the switch | One power strip (wall plug) | Network switch, 5 sockets (round power plug) | power |
| 3 | Sound card to computer | Sound card: USB (USB-B) | Computer of the mixer: USB 2, lower (USB-A) | sound, as numbers |
| 4 | Headphones | Sound card: PHONES (jack 6.3 mm) | Your headphones (their own cable) | sound, as a voltage |
| 5 | Room | Sound card: PLAYBACK OUTPUTS A, 1/L and PLAYBACK OUTPUTS A, 2/R (2 x RCA) | Speakers with their own power: check what your speakers have (2 x RCA) | sound, as a voltage |
| 6 | Player A | Player A: network (network plug) | Network switch, 5 sockets (network plug) | sound, as numbers |
| 7 | Player B | Player B: network (network plug) | Network switch, 5 sockets (network plug) | sound, as numbers |
| 8 | Switch to computer | Network switch, 5 sockets (network plug) | Computer of the mixer: network (network plug) | sound, as numbers |

<!-- /cables of way 2 -->

**The clocks.** Player A counts its own 48,000, player B too, and so does the card of the mixer. They are never exactly equal. If two of them differ by 100 millionths, one runs 4.8 numbers per second ahead of the other, 288 in a minute [calculated, 100 millionths is an example]. So the mixer keeps a small store for each player, and plays it a tiny bit faster or slower. Without that, the store runs empty or full, and you hear a gap.

**When player A goes:** its numbers stop coming. The mixer sees it within some milliseconds, fades A out and goes on with B, which has a store of its own. When A comes back, its store must fill first.

<!-- losses of way 2 -->

| Taken away | The room still gets | The headphones can still get |
| --- | --- | --- |
| Cable 1: Power of the computer | nothing | nothing |
| Cable 2: Power of the switch | nothing | nothing |
| Cable 3: Sound card to computer | nothing | nothing |
| Cable 4: Headphones | A and B | nothing |
| Cable 5: Room | nothing | A and B |
| Cable 6: Player A | B | B |
| Cable 7: Player B | A | A |
| Cable 8: Switch to computer | nothing | nothing |
| One power strip | nothing | nothing |
| Computer of the mixer (Raspberry Pi 5) | nothing | nothing |
| Sound card (Behringer UMC204HD) | nothing | nothing |
| Network switch, 5 sockets | nothing | nothing |
| Player A | B | B |
| Player B | A | A |

<!-- /losses of way 2 -->

The switch and cable 8 are two more things that carry both players.

## The two ways side by side

| | Way 1: red and white | Way 2: network |
|---|---|---|
| Clocks that the mixer has to correct | None | One for each player |
| Program | The mixer's sound and its live inputs exist, tested with a pretend card. Opening a real one is missing | The correction in the mixer exists, tested with pretend players. A sender and a receiver over a network don't |
| A CDJ, a phone or any other mixer | Works | Doesn't work. It needs red and white sockets anyway |
| Delay from a press to the sound | About 26 to 37 ms [calculated] | About 21 ms [calculated, with a store of 5 ms as a guess] |
| Sound quality | Two more changes between numbers and voltage | The numbers arrive as they are, apart from the correction |
| Hum between the boxes | Possible: all boxes share the ground of the cables | Not over this cable: a network socket passes the signal through a small transformer. The cable must have no metal shield (U/UTP) |
| The mixer knows that a player is gone | It only sees silence, after 5 s | Yes, after 100 ms |
| It can also carry | Nothing | The tempo for the echo, and later the library of the other player |
| In the player | Needs its sound card | The sound card could go, but then the player can't play into anything else |

**Our advice:** build way 1 first. It uses the sockets that the [player's plan](../../ROADMAP.md) already has, it takes any other source, and it needs the least new program. A network cable can come later beside it, for the tempo. If the delay turns out to be too long, way 2 is one of the two answers. The other one is a sound card on the pins of the computer.

How the delay was counted, at 48,000 and with blocks of 128 in the mixer: one block to come in (2.7 ms), one to be mixed (2.7), the way out of a USB card (7.7, the figure that we calculated for the player's test card), and the mixer's limiter (1.5). Together 14.6 ms. The player adds 11 to 22 ms with its test card. **None of this is measured by us.**

The owner with the PC [measured this card](https://discourse.ardour.org/t/behringer-umc204hd-and-umc404hd/104756): 305 numbers on top of its blocks, in and out together. With two blocks of 128 and our limiter, that makes 13 ms. With three blocks, 16 ms [calculated from their measurement]. So 14.6 is a fair guess.

For way 2: one block in the player (2.7), the network (1, a guess), the store (5, a guess), one block to be mixed (2.7), the way out (7.7) and the limiter (1.5). Together 20.6 ms.

### Looked at, and put aside

- **S/PDIF, the digital cable of a CDJ.** A [CDJ-3000](https://downloads.support.alphatheta.com/manuals/dj-players/CDJ-3000/CDJ-3000_DRI1586A_manual.pdf) has it on one RCA socket (96 kHz, 24 bit). Each cable brings the clock of its player, so the mixer needs a receiver for each player and the same correction as way 2. HiFiBerry's [board with an input](https://www.hifiberry.com/shop/boards/hifiberry-digi-io/) costs €49.90, has one input, was out of stock, and [doesn't notice the speed of what comes in](https://www.hifiberry.com/docs/hardware/comparison-of-hifiberry-cards-for-audio-recording/). Each player would need a sender too, [from €29.90](https://www.hifiberry.com/shop/boards/digiplus-standar/).
- **USB from the player to the mixer.** For that, a Raspberry Pi 5 must act as a sound card. As far as we know, the one socket that can do it is the one that gives it power.
- **Two cheap cards with two ways in and out each.** €58 for two UM2. But they have two clocks, so the program needs the correction of way 2, without its advantages.
- **[MOTU M4](https://www.thomann.fr/motu_m4.htm),** €289: three times the price.
- **Wireless.** A gap at a party is worse than a cable.

## What it costs

<!-- baskets -->

| Basket | Sum | What is in it | Not in the sum |
| --- | --- | --- | --- |
| First try, with parts of the first player | **€111.05** | Behringer UMC404HD, Cordial EU 1 PC, the sssnake YPK2030, the sssnake SRR2030 | the computer and the small sound card of the first player, a Mac and a phone. An adapter for the checks (€2.99). The program that opens the card isn't written |
| Way 1: red and white cables, with its own computer | **€304.55** | Raspberry Pi 5, Official 27 W supply, Official Active Cooler, Official microSD, Behringer UMC404HD, Cordial EU 1 PC, the sssnake YPK2030, the sssnake SRR2030 | the same program |
| Way 2: network cables, with its own computer | **€289.55** | Raspberry Pi 5, Official 27 W supply, Official Active Cooler, Official microSD, Behringer UMC204HD, the sssnake SRR2030, TP-Link LS1005G, 3 x Network cable | shipping from LDLC. The program that sends the sound doesn't exist |
| Way 1 later, inside a box: two boards on the computer | **€346.40** | Raspberry Pi 5, Official 27 W supply, Official Active Cooler, Official microSD, HiFiBerry DAC8x, HiFiBerry ADC8x, Behringer HA400, 3 x the sssnake YRK2015 | shipping from HiFiBerry, and a cable from a small jack to the stereo jack 6.3 of the amplifier |

<!-- /baskets -->

Not in any sum: the players, the speakers, the headphones, knobs and sliders, and a box. Headphones with a small plug need an [adapter to the large jack](https://www.thomann.fr/the_tbone_headphone_adapter.htm) (€2.99). Speakers without red and white sockets need another cable 5, and a phone without a round socket needs its own adapter. Kubii ships for free from €75, Thomann from €69.

<!-- parts -->

| Part | Price | Shop | On 24 December |
| --- | --- | --- | --- |
| [Raspberry Pi 5, 4 GB](https://www.raspberrypi.com/products/raspberry-pi-5/) | €139.80 | [Kubii](https://www.kubii.com/fr/cartes-nano-ordinateurs/4106-raspberry-pi-5-3272496315938.html) | in stock |
| [Official 27 W supply](https://www.raspberrypi.com/products/27w-power-supply/) | €12.90 | [Kubii](https://www.kubii.com/fr/alimentations/4107-1818-alimentation-raspberry-pi-27w-usb-c-3272496315761.html) | in stock |
| [Official Active Cooler](https://www.raspberrypi.com/products/active-cooler/) | €6.00 | [Kubii](https://www.kubii.com/fr/ventilateurs-dissipateurs-thermiques/4109-ventilateur-dissipateur-officiel-pour-raspberry-pi-5.html) | in stock |
| Official microSD, 32 GB | €34.80 | [Kubii](https://www.kubii.com/fr/support-de-stockage/4392-2101-carte-sd-officielle-raspberry-pi-3272496319158.html) | in stock |
| [Behringer UMC404HD, with its supply and its USB cable](https://www.behringer.com/en/products/0805-AAT) | €95.00 | [Thomann](https://www.thomann.fr/behringer_umc404hd.htm) | in stock |
| Cordial EU 1 PC, two RCA to two jacks 6.3, 1 m | €6.60 | [Thomann](https://www.thomann.fr/cordial_eu_1_pc_elements.htm) | in stock |
| the sssnake YPK2030, one small jack 3.5 to two jacks 6.3, 3 m | €3.85 | [Thomann](https://www.thomann.fr/the_sssnake_ypk2030.htm) | in stock |
| the sssnake SRR2030, two RCA to two RCA, 3 m | €5.60 | [Thomann](https://www.thomann.fr/the_sssnake_cck3.htm) | in stock |
| Behringer UMC204HD, 2 in and 4 out | €69.00 | [Thomann](https://www.thomann.fr/behringer_u_phoria_umc204hd.htm) | **in 5 to 7 weeks** |
| [TP-Link LS1005G, 5 sockets, with its supply](https://www.tp-link.com/us/home-networking/5-port-switch/ls1005g/) | €16.95 | [LDLC](https://www.ldlc.com/fiche/PB00389134.html) | **not online**, in 10 shops |
| Network cable, category 6, 1 m | €1.50 | [LDLC](https://www.ldlc.com/fiche/PB00183933.html) | in stock |
| [HiFiBerry DAC8x, 8 ways out, on the pins of the Pi 5](https://hifiberry.com/?p=201764) | €59.90 | [HiFiBerry](https://www.hifiberry.com/shop/boards/hifiberry-dac8x/) | **out of stock** |
| [HiFiBerry ADC8x, 8 ways in, on top of the DAC8x](https://www.hifiberry.com/docs/data-sheets/datasheet-adc8x-add-on/) | €69.90 | [HiFiBerry](https://www.hifiberry.com/shop/boards/hifiberry-adc8x/) | in stock |
| Behringer HA400, headphones amplifier | €15.90 | [Thomann](https://www.thomann.fr/behringer_ha400.htm) | in stock |
| the sssnake YRK2015, one small jack 3.5 to two RCA, 1.5 m | €2.40 | [Thomann](https://www.thomann.fr/the_sssnake_yrk2015.htm) | in stock |

<!-- /parts -->

- **The computer costs more than the card.** The mixer needs less than 20 MB of memory for its sound, so the smallest Raspberry Pi 5 (1 GB) should do [guess: the rest of the program isn't written]. It was €79.95 at [LDLC](https://www.ldlc.com/fiche/PB00718329.html), out of stock. That would save about €60.
- **The two boards of HiFiBerry** sit on the computer and take no USB. Their inputs take [2.1 V](https://www.hifiberry.com/docs/data-sheets/datasheet-adc8x-add-on/), just enough for a CDJ. They have no knobs that can be set wrong, and probably a shorter delay. But all their sockets are small jacks, they have no headphones amplifier, the lower board was out of stock (€84.90 on order at [Audiophonics](https://www.audiophonics.fr/en/dac-and-interface-modules/hifiberry-dac8x-p-19621.html)), and whether both fit above the cooler is unknown. **For the program:** Linux opens them with [8 numbers in and 8 out](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/sound/soc/bcm/rpi-simple-soundcard.c), and we would use the first four.

## Before anybody listens

**There is no listening test in this plan, and it can't be written yet.** We don't know how loud `PHONES` gets, and the program that would play the tone doesn't exist.

The ears aren't needed for the first questions. The card has four outputs and four inputs. Cables 6 and 7 can bring its outputs back into its own inputs, and the program shows a number for each. So the card measures itself. The headphones and cable 5 stay away from the card.

### What is missing for the first check

<!-- missing -->

|  | What | On 25 December |
| --- | --- | --- |
| 1 | A program that opens this one card by its name and its USB number, with the same block and the same number of blocks in and out. It never takes another card. | Missing. The part behind it exists: `mixer/live`, tested with a pretend card |
| 2 | A test tone on exactly one of the four outputs, at a level that the program states. While this tool runs, **the mix reaches no output**. The tone starts with a press, ends by itself, and stays off when the card comes back. | Missing |
| 3 | A log with the time, for each second and each change: `card`, `losses`, `outs`, `blocks`, `short`, `levels` and `full`. Also the longest pause between two blocks, and how often the driver reports a gap, because `losses` misses most short ones. When asked, it writes the four outputs into a file. | The named values exist. The log, the longest pause and the driver's gaps don't |
| 4 | Test sounds for the players: a note on the left side only, one on the right side only, each at the full volume of a file, and the same two 20 dB quieter. | Missing |
| 5 | An adapter from the small jack of cable 7 to the large socket `PHONES`. | Not in any sum. [€2.99](https://www.thomann.fr/the_tbone_headphone_adapter.htm) |

<!-- /missing -->

### When to stop

**A stop ends in a quiet place.** In this order: the tone or the note goes off. `PHONES` and every volume of the sources go to their lowest end. `MIX` goes to PB and `MONITOR` to B. The cables 6 and 7 come out of the card. Write down the time and the numbers, find the reason, and begin again with check 1, unless the check says that the plan stops there. Do the same when you stop for the day.

**When nothing arrives, a higher volume is never the answer.** It is a switch, a socket or a dead card, and the next sound could be too loud.

In the checks 9 and 10, something is pulled out on purpose. Each of them names what is no reason to stop there. Everything else on this list still is.

<!-- stops -->

- `card` isn't `Running`, `losses` is higher than when the check began, or `blocks` stands still or began again at 0.
- `short` rises after the first 10 seconds of the program, the driver reports a gap, or the longest pause is longer than the card's blocks last together.
- `outs` is below 4.
- `full` rises on any input, or a `CLIP` lamp lights up.
- An input moves or leaks that should be silent, or the one that should move doesn't.
- A level rises while the tone stays the same. In the checks 4 to 6, sound can go round inside the card: `INPUT 3`, `MIX`, `PHONES`, cable 7, and `INPUT 3` again.
- The lamp `+48 V` is lit, or something gets warm that was cold.
- Any sound can be heard, from anything.

<!-- /stops -->

### The ten checks

They come in this order, because a later one builds on the numbers of an earlier one.

- **Nobody wears headphones or earphones, and none are plugged into anything.** Also not into the small sound card of player A.
- **The sources are silent for the room too, and that takes more than a plug.** Bluetooth is off on both, because paired earphones or a speaker can sound without a cable. The phone is in flight mode, and no alarm is set. On the Mac: choose its own speakers, mute them, and only then choose the sound card. The keys for the volume often change only the output that is chosen. Between two checks, the notes are off and every volume of a source is at its lowest place.
- **All trims are 1.** In the checks 3 to 6 the mix reaches no output, only the test tone does, always 20 dB below full. So nothing can go round in a circle through the program.
- **Read each level twice: with the tone off, and with the tone on.** Wait 10 seconds after each change, because the level falls slowly. The level with the tone off is the floor of that input. **In every check, each floor is below -80 dB.** Otherwise a hum hides too much: stop.
- **An input moves** when the tone lifts it at least 10 dB above its floor. **It is silent** when the tone lifts it by less than 3 dB. What lies between is a leak: stop, and write down how much. How much may leak isn't decided. The checks 7 and 8 have a rule of their own for the other side of the same source.

**The numbers in the checks are our proposals, for a signal in a cable.** The first real card will correct them. They say nothing about ears.

<!-- checks -->

**1. The switches, by eye**

- *Plugged in:* Nothing. No power.
- *Do:* Write down what you see, and only then compare it with this list. Do it twice, better with a second person. `+48 V` off, `LINE` four times, no `PAD`, no `MONO`, `MIX` at the end marked PB, `MONITOR` pressed, the four `GAIN` knobs and `PHONES` at their lowest end. Each player has a charger or a battery of its own.
- *Passes only when:* Both readings are the same as this list.
- *It can't tell:* For some of the mistakes in the table below, looking is the only check.

**2. The card alone**

- *Plugged in:* Cables 1, 2 and 3. **Nothing in the outputs and nothing in `PHONES`.**
- *Do:* Let the program run for two hours without any tone. Write down the level of each input: that is its floor. Write down the name of the card, and where the volume controls stand that Linux has for it. They must not move again until the last check.
- *Passes only when:* `card` is `Running` all the time, `outs` is 4, `losses` is 0, `short` doesn't rise after the first 10 seconds, `blocks` goes on rising, `full` doesn't, and the driver reports no gap. Each floor is below -80 dB. The lamp for power is lit and `+48 V` is dark.
- *It can't tell:* Four silent inputs are also what a card shows whose inputs don't work. The next check finds that.

**3. The outputs of the room, measured by the card**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from `PLAYBACK OUTPUTS A` to `INPUT 1` and `2`. Later the same cable to `INPUT 3` and `4`.
- *Do:* The tone on output 1, then 2, 3 and 4, one at a time. Then all of it again with the plugs in `INPUT 3` and `4`.
- *Passes only when:* Output 1 moves only input 1, and output 2 only input 2. Later it is 3 and 4. Outputs 3 and 4 move nothing. Each level is within 10 dB of -37 dB [calculated], and the four are within 3 dB of each other.
- *It can't tell:* It doesn't see cable 5 or the speakers. If `PAD` is pressed on all four inputs, nobody knows whether the level leaves the window: the maker doesn't say how much `PAD` takes away.

**4. Is `MIX` at its end?**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from `PLAYBACK OUTPUTS B` to `INPUT 1` and `2`. Cable 7, with the adapter, from `PHONES` to `INPUT 3` and `4`.
- *Do:* Put `MONITOR` on A, for this check only. Turn `PHONES` from its lowest end to its middle, and mark the place. **This mark is for a cable, and never for ears.** The tone on output 1, then 2: this shows that `PHONES` and cable 7 work. Then `MIX` to its middle, and the tone on output 3: this shows that the check can see `MIX`. Then `MIX` back to PB, and the tone on output 3, then 4.
- *Passes only when:* Output 1 moves only input 3, and output 2 only input 4. With `MIX` in the middle, output 3 moves the inputs 1 and 3. If input 4 moves too, `MONO` is pressed. With `MIX` at PB, output 3 moves only input 1, and output 4 only input 2.
- *It can't tell:* It follows from the guide: with `MONITOR` on A, `MIX` also works on `PHONES`. Nobody has tried it. **A knob that is only a little away from its end can pass.** With `MIX` in the middle, input 3 gets only a weak sound, at best about -64 dB [a guess], and maybe too little to move. Then this check has failed, and **the plan stops here** until somebody finds a better one. Nobody turns anything up to make it pass.

**5. The headphones socket, measured by the card**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from `PLAYBACK OUTPUTS B` to `INPUT 1` and `2`. Cable 7, with the adapter, from `PHONES` to `INPUT 3` and `4`.
- *Do:* Put `MONITOR` back on B. The tone on output 1, then 2, 3 and 4. Mark the plug of cable 7 that moves input 3: it is the left one.
- *Passes only when:* Outputs 1 and 2 move nothing. Output 3 moves only the inputs 1 and 3, and output 4 only 2 and 4.
- *It can't tell:* It doesn't say how loud headphones would be. For that, the voltage has to be measured.

**6. Does `MIX` reach the sockets of the room?**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from `PLAYBACK OUTPUTS A` to `INPUT 1` and `2`. Cable 7, with the adapter, from `PHONES` to `INPUT 3` and `4`.
- *Do:* With `MIX` at PB, the tone on output 1, then 2: this shows that cable 6 works. Then the tone on output 3. While it plays, turn `MIX` to its middle, wait 10 seconds and read. Then to its other end, wait and read. Then back to PB. Input 3 shows that the tone still plays. The same with output 4, and input 4. Then do the checks 4 and 5 again, in this order: they prove where both switches stand now. At the end, `PHONES` goes back to its lowest end.
- *Passes only when:* Output 1 moves only input 1, and output 2 only input 2. Output 3 moves only input 3, and output 4 only input 4, at every place of `MIX`. If input 1 or 2 moves or leaks when `MIX` turns, the room's sockets aren't clean, and this wiring has to change.
- *It can't tell:* The guide speaks only of `MAIN OUT` and `PHONES`. So this asks something that nobody knows. A leak can be weak here, about -64 dB for the whole track [a guess], and still be clearly heard in a room. So write down how much each input rose, also when it passed.

**7. Player A, at its loudest**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from player A to `INPUT 1` and `2`. **Nothing in the outputs and nothing in `PHONES`.**
- *Do:* First make the source silent for the room, as above. Then every volume that goes into the cable at its **highest** place, because it can be turned there later. The note on the left side only, at the full volume of a file, then 20 dB quieter. The same on the right side. **At the end: the note off, then every volume of the source at its lowest place.** Only then may anything else go into it.
- *Passes only when:* Left moves input 1, and input 2 stays at least 30 dB below it. Right moves input 2, and input 1 stays as far below. The inputs of the other pair are silent. The quieter note is measured 20 dB lower, within 1 dB. `full` doesn't rise and `CLIP` stays dark. Write down how far left and right are from each other: `trim` can make them equal later, and never the `GAIN` knobs.
- *It can't tell:* A source always lets a little of one side into the other, and nobody told us how much. So a silent other side isn't asked for here. Two equal levels prove nothing: they are also equal when both sides are cut. That is why the quieter note is there. A volume of the source that wasn't at its highest place isn't found.

**8. The other source, at its loudest**

- *Plugged in:* Cables 1, 2 and 3. Cable 7 from the other source to `INPUT 3` and `4`. **Nothing in the outputs and nothing in `PHONES`.**
- *Do:* First make the source silent for the room, as above. Then every volume that goes into the cable at its **highest** place, because it can be turned there later. The note on the left side only, at the full volume of a file, then 20 dB quieter. The same on the right side. The marked plug belongs in `INPUT 3`. **At the end: the note off, then every volume of the source at its lowest place.** Only then may anything else go into it.
- *Passes only when:* Left moves input 3, and input 4 stays at least 30 dB below it. Right moves input 4, and input 3 stays as far below. The inputs of the other pair are silent. The quieter note is measured 20 dB lower, within 1 dB. `full` doesn't rise and `CLIP` stays dark. Write down how far left and right are from each other: `trim` can make them equal later, and never the `GAIN` knobs.
- *It can't tell:* A source always lets a little of one side into the other, and nobody told us how much. So a silent other side isn't asked for here. Two equal levels prove nothing: they are also equal when both sides are cut. That is why the quieter note is there. A volume of the source that wasn't at its highest place isn't found.

**9. One source goes**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from player A to `INPUT 1` and `2`. Cable 7 from the other source to `INPUT 3` and `4`. **Nothing in the outputs and nothing in `PHONES`.**
- *Do:* Both sources are silent for the room, as above, and play the quieter note at a low volume, at which the inputs still move. Now the mix reaches the outputs, and both sliders are up. The program writes its four outputs into a file. Pull cable 6 out of the card 20 times, then switch player A off. In the first try that means pulling the USB cable out of its sound card. **The Mac may then go on through its own speakers, or through anything it is paired with.** So look once more, before the first pull, that they are muted and that Bluetooth is off. Then the same with cable 7 and the other source. At the end: both notes off, then every volume of the sources at its lowest place.
- *Passes only when:* The levels of the other source go on. `card` stays `Running`, `losses` and `short` stay the same, `blocks` goes on rising, and the driver reports no gap. The file has no gap in the other source.
- *It can't tell:* The size of the click is in the file. With a pretend cable it was clear: only 8 to 11 dB below the note.
- *No reason to stop here:* The two inputs of the pulled source go silent, hum or click, and `full` or `CLIP` may answer on these two. All the rest of the list still counts.

**10. The card goes and comes back**

- *Plugged in:* Cables 1, 2 and 3. Cable 6 from player A to `INPUT 1` and `2`. Cable 7 from the other source to `INPUT 3` and `4`. **Nothing in the outputs and nothing in `PHONES`.**
- *Do:* Both sources play the quieter note, as before. Pull cable 3 and put it back, 20 times. Then only cable 2, once. Then both. Afterwards: both notes off, every volume of the sources at its lowest place, all trims at 1, and **the tool of the tone running, so that the mix reaches no output.** Only then take cables 6 and 7 out, and do check 3 again with cable 6.
- *Passes only when:* The program says that the card is gone, shows no levels, and blames neither player. Afterwards it is the same card with 4 outputs, `losses` is one higher for each time that it was gone, the volume controls of Linux stand where they stood in check 2, and check 3 passes again.
- *It can't tell:* A pause below 200 ms that the driver doesn't report isn't counted. Only the longest pause in the log shows it. After a return the mix plays again by itself: that is why nothing may be plugged into the outputs here.
- *No reason to stop here:* While the card is away: `card` says `Gone`, `blocks` stands still, `losses` rises when it comes back, `short` may rise, the longest pause is long, the driver reports gaps, and the levels are missing. A few seconds after each return, all that must be over.

<!-- /checks -->

### Which check finds which mistake

A small model of the card was asked for each mistake. It takes the maker's guide as true, and guesses what the guide doesn't say: how loud `PHONES` is in the middle, how much is lost on the way through `MIX`, and a floor of -90 dB. **A real card can hide what the model finds.**

<!-- finds -->

| Mistake | Found by check |
| --- | --- |
| The card is dead | 2, 3, 4, 5, 6, 7, 8 |
| The card was away for more than 200 ms, or the driver reported it | 2, 3, 4, 5, 6, 7, 8 |
| The card stood still for less than 200 ms, and only the longest pause in the log shows it | 2, 3, 4, 5, 6, 7, 8 |
| Input 1 hums | 2, 3, 4, 5, 6, 7, 8 |
| `MONITOR` on A | 5, 6 |
| `MIX` clearly away from its end | 4 |
| `MIX` a little away from its end | **none.** Only by looking |
| `MIX` also reaches the sockets of the room | 6 |
| `MONO` pressed | 4 |
| Left and right changed over at player A | 7 |
| Left and right changed over at the other source | 8 |
| Cable 6 isn't in, or is broken | 3, 4, 5, 6, 7 |
| Cable 7 isn't in, or `PHONES` gives nothing | 4, 5, 6, 8 |
| The plugs of the room in `PLAYBACK OUTPUTS B` | 3, 6 |
| `INST` on one input | 3, 7 |
| `INST` on all four | 3, 7, 8 |
| `PAD` pressed on one input | 3 |
| One `GAIN` knob turned up | 3 |
| Two `GAIN` knobs so high that both sides are cut | 3, 7 |
| Both sides cut before the numbers are full | 3, 7, 8 |
| `PAD` pressed on all four | **none.** Only by looking |
| `+48 V` on | **none.** Only by looking |
| One charger for both players | **none.** Only by looking |
| A source whose own volume can still go up | **none.** Only by looking |

<!-- /finds -->

Cable 5 in the wrong sockets isn't in the list, because cable 5 isn't plugged in yet. A listening test will have to look for it.

### What must be known before a listening test

<!-- before listening -->

|  | What | On 25 December |
| --- | --- | --- |
| 1 | Every check above has passed twice, with its numbers written down. | None has been done |
| 2 | The voltage at `PHONES`, for each place of the knob that will be used. Measured twice, and the higher one counts: with a resistor in place of the headphones, with as many ohms as they have, and with nothing in the socket except the meter. Headphones don't have the same ohms at every pitch, so the resistor alone can show too little. At low and at high pitches, with a meter that is made for them, because a simple one can show too little at high ones. With a steady tone at the loudest number that the program can send (0.89 of full volume, its limiter), and never at a quiet tone. | Not measured. The maker prints one number for all outputs (+3 dBu), and doesn't say if it counts for `PHONES` |
| 3 | How loud these headphones are, from their maker, **with its unit**. Some makers say it for 1 volt, others for 1 milliwatt. At 32 ohm, the same headphones are 15 dB louder at 1 volt than at 1 milliwatt. And the number often counts for one pitch only. For the room: a sound level meter. | Not known: no headphones are chosen |
| 4 | Room for what the steady tone doesn't show. Between two numbers the wave can be higher: up to 4.7 dB was measured behind our limiter. And a wave with a flat top carries 3 dB more than a steady tone with the same peak. | Not included in any number yet |
| 5 | The loudest level that is allowed at the ear, and for how long, from a health authority that the plan names. | Not chosen. **We name no number** |
| 6 | What the mixer does when its card comes back. Today it plays again by itself after 40 ms, as loud as before. | Open. The owner decides |
| 7 | An order for switching on and off. What can sound is plugged in last and pulled out first. It is out before anybody touches cable 1, 2 or 3, and after each loss of the card. | Not written |
| 8 | A listening test, written with these numbers, that also looks where cable 5 goes, and read by somebody who didn't write it. | Not written |

<!-- /before listening -->

With the voltage, the maker's number and the margins, somebody can calculate the loudest sound at the ear: the loudness at 1 volt, plus 20 times the logarithm (base 10) of the volts, plus the margins. It has to be the loudest sound that the program can ever send, because a player can get louder at any moment. **This sum gives no permission by itself.** It is one of the eight points above.

This only holds while `MONITOR` is on B. On A, a wrong `MIX` sends the inputs to `PHONES` past the program and past its limiter.

### What the program can show

These values exist in `mixer/live` at commit `d2e4573e`, which isn't merged yet.

<!-- reads -->

| Value | Part of | What it says |
| --- | --- | --- |
| `card` | `View` | `Running`, or `Gone` 200 ms after the last block |
| `losses` | `View` | how often the card was away and came back. It counts what the driver reports, and pauses above 200 ms. It starts at 0 again with the program |
| `outs` | `View` | how many outputs the card has |
| `levels` | `View` | the peak of the inputs 1 to 4, after the trim. It falls by 20 dB in 1.7 seconds. Nothing while the card isn't running |
| `full` | `View` | how many numbers came in at full volume on each input, before the trim. It never goes down |
| `blocks` | `Shared` | how many blocks were made. It stands still when the card does |
| `short` | `Shared` | how many frames the card asked for and didn't bring. It never goes down |
| `trim` | `Shared` | a factor for one input, from 0 to 4 |
| `meters` | `Shared` | how loud the room and the headphones are, as numbers |
| `card_gone` | `Shared` | the driver's word that the card is gone |

<!-- /reads -->

Four things are easy to get wrong:

- **`levels` comes after the trim, and `full` before it.** With a trim of 0.5, a wave that is cut shows half a level and looks harmless. So all trims are 1 in the checks, and `full` is read each time.
- **`full` finds only a wave that is cut at the end of the numbers.** The card can cut it earlier. That is why each source also plays a note that is 20 dB quieter.
- **`losses` counts a pause only when the driver reports it or when it is longer than 200 ms.** And it begins at 0 again when the program starts again. The value `unfed` goes back to 0 at the next good block, so the checks read `short`.
- **The program calls an input silent below -60 dB.** For these checks that is too coarse: a track that leaks into the room can stand at -64 dB here. So the checks compare each input with its own floor.

## What only real parts can say

1. Whether the card runs on a Raspberry Pi 5 without a gap, with blocks of 128, in and out at once, for 2 hours.
2. The real delay, from a press on the player to the sound in the room and in the headphones.
3. The click and the hum when a cable comes out with its slider up, and when a player loses its power. And whether the card ever disappears from Linux while somebody pulls a cable.
4. Whether `PLAYBACK OUTPUTS A` stay clean when `MIX` is turned. The guide only speaks of `MAIN OUT` and the headphones.
5. How much voltage `PHONES` gives, and how loud that is in the chosen headphones.
6. How much of the headphones reaches the room inside the card. The program leaks nothing, but wires can.
7. Hum with everything on one power strip, and with the players on another one.

## For the owner

- How much may the first mixer cost? The first try needs €111.05, and the computer and the test sound card of the first player.
- Should a guest be able to plug a CDJ into it? Then the red and white sockets stay for good.
- When the card was gone and is back, may the room play again by itself, or only after a press?

## How this was checked

`bun hardware/mixer/check.ts` follows each sound from its socket to each ear, and each clock. It takes away every cable and every box in turn, compares the lists with the drawing's plan and the baskets with the cables, and puts mistakes into all of them on purpose, to see that it finds them. The lists on this page, the drawing and `channels.json` are made from [`plan.ts`](plan.ts) with `--write`. **It checks the plan. It knows nothing about real parts.** Which socket plays which number comes from the maker's guide, and that the two players share no supply is a rule that we wrote down. The check takes both as given.

It also asks a small model of the card which check would find which mistake, and compares the answer with the list above. **It can't read.** It doesn't know whether a sentence is dangerous. It only notices when a word of this page changes, and then fails until somebody who didn't write it has read it again. So far that was an AI agent. **No person has read it for this purpose.**

Two AI agents that didn't make this plan attacked it, one after the other. The first one found a first try that couldn't be wired with its own parts, and five wrong plans that the check let through. The second one found that the listening steps could end very loud in somebody's ears, and that they missed left and right changed over, waves that are cut, and a card that was gone for a moment. That is why those steps are gone. It also read the ten checks twice, and found faults both times. They are repaired.
