# The first mixer on a table: sockets, cables and parts

**Which parts and cables let one player stop while the other one goes on, in the room and in the headphones?**

A sound card with four ways in and four ways out, on a computer of its own, and a pair of red and white cables from each player. The card counts with one clock for all eight. When a player goes, two of its inputs become silent, and nothing waits for them.

This is a study for [chapter 10](../../ROADMAP.md), made ahead of time. **It is a proposal. Nothing is bought, wired or tried, and nothing here is decided.** Prices and stock are of 24 December 2026.

## In short

- **To begin with: a [Behringer UMC404HD](https://www.behringer.com/en/products/0805-AAT), €95.** It is the cheapest one that we found in stock that has four ways in and four ways out, and whose headphones socket can play something else than the room.
- **The first try costs €109.30,** with the Raspberry Pi of the first player as its computer, and a phone and a Mac as the two sources. With a computer of its own, the mixer costs €302.80.
- **Two switches on that card can spoil the cue.** With `MIX` in the middle, the `MAIN OUT` sockets play the raw inputs too, so the next track would leak into the room. So the room uses the `PLAYBACK OUTPUTS A`. With `MONITOR` on A, the headphones only repeat the room. The program can't see either switch.
- **A network cable for each player is the digital way.** It is quicker, and gives no hum between the boxes [expected]. But each player then has a clock of its own that the mixer must correct, and the program for it doesn't exist. Keep it for later.
- **The weak side of the analogue way is the delay.** About 15 ms more between a press and the sound [calculated, needs hardware].

![The sockets and the seven numbered cables](connections.svg)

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
| 4 | Headphones | Sound card: PHONES (jack 6.3 mm) | Your headphones (jack 6.3 mm) | sound, as a voltage |
| 5 | Room | Sound card: PLAYBACK OUTPUTS A, 1/L and PLAYBACK OUTPUTS A, 2/R (2 x RCA) | Speakers with their own power: check what your speakers have (2 x RCA) | sound, as a voltage |
| 6 | Player A | Player A: white, left and red, right (2 x RCA) | Sound card: INPUT 1 and INPUT 2 (2 x jack 6.3 mm) | sound, as a voltage |
| 7 | Source B | Another source: headphones socket (small jack 3.5 mm) | Sound card: INPUT 3 and INPUT 4 (2 x jack 6.3 mm) | sound, as a voltage |

<!-- /cables of way 1 -->

Cable 7 is for the first try, with a phone or a Mac. A second player gets the same cable as player A, into inputs 3 and 4. Headphones with a small plug need an adapter to the large jack.

**From player A to the room:** its white socket, cable 6, `INPUT 1`, the card's clock, cable 3 as input 1, the mix, cable 3 as output 1, `PLAYBACK OUTPUTS A 1/L`, cable 5, the left speaker. The red side takes `INPUT 2`, output 2 and `2/R`.

**From player B to the headphones:** cable 7, `INPUT 3` and `4`, the card's clock, cable 3, the mix with Cue on B, outputs 3 and 4, the `MONITOR` switch on B, `PHONES`, cable 4.

### What goes on when something goes away

<!-- losses of way 1 -->

| Taken away | The room still gets | The headphones can still get |
| --- | --- | --- |
| Cable 1, power of the computer | nothing | nothing |
| Cable 2, power of the sound card | nothing | nothing |
| Cable 3, sound card to computer | nothing | nothing |
| Cable 4, headphones | A and B | nothing |
| Cable 5, room | nothing | A and B |
| Cable 6, player a | B | B |
| Cable 7, source b | A | A |
| One power strip | nothing | nothing |
| Computer of the mixer (Raspberry Pi 5) | nothing | nothing |
| Sound card (Behringer UMC404HD) | nothing | nothing |
| Player A | B | B |
| Another source: a phone, the Mac, later player B | A | A |

<!-- /losses of way 1 -->

The headphones get a track only while its Cue button is on. The list shows what can still arrive.

- **Nothing of A is in the way of B.** They share no cable and no supply on the side of the players. A phone or a Mac runs on its battery or its own supply.
- **The mixer doesn't notice that A is gone.** The card gives no error. It measures silence, or a little noise from an open cable. So there is nothing to repair when A comes back: it is there at once.
- **The mixer itself is the one thing that must not fail.** Its computer, its card, their supplies and cable 3 carry both players. That is so on every mixer.
- **Not known:** how loud the click is when a plug comes out while its slider is up, and whether an open cable hums. The mixer limits what leaves it to -1 dB, but a click below that is still a click. Close the slider first, as on any mixer. The test in chapter 10 pulls the plug with the slider up, and writes down what is heard.

## The card, socket by socket

From the maker's [page](https://www.behringer.com/en/products/0805-AAT) and [guide](https://cdn-media.empowertribe.com/22c46831a036466488c3ddb886985b41/QSG_BE_0805-AAT_U-PHORIA-Series_WW.pdf), points 3, 7, 8, 21 and 24.

- **In:** four sockets that take a large jack or an XLR plug. On `LINE` they take up to +20 dBu. The test sound card of the player gives [0 dBu](https://www.behringer.com/en/products/0805-AAL?tab=specifications) at most, and the later one [2 V](https://www.raspberrypi.com/products/dac-plus/), which is +8.2 dBu [calculated]. Both fit. On `INST` the limit is -3 dBu, and both would distort.
- **Each input has its own GAIN knob,** without a click in the middle. Left and right of one player are two knobs. So they have to be set with a test tone, and the program should correct the rest, for each of the four numbers.
- **Out:** `PLAYBACK OUTPUTS A` play outputs 1 and 2, `B` play 3 and 4. Each one has an RCA socket and a jack. They give +3 dBu at most, which is 1.1 V.
- **The headphones:** the guide says that the `MONITOR A/B` switch gives them outputs 3 and 4 "when engaged". The maker's page names this "monitor A/B for cueing".
- **`+48 V`** is for microphones. It must stay off.
- **Power:** its own supply is in the box, so it doesn't count on the USB power of the computer.

### The headphones socket, on any card

Four ways out are not enough. The headphones socket must be able to play 3 and 4. On a card where it only repeats 1 and 2, a small headphones amplifier on outputs 3 and 4 does the job, for example a [Behringer HA400](https://www.thomann.fr/behringer_ha400.htm) (€15.90) with a stereo cable. On a card with two ways out there is no way: the room and the headphones are the same sound.

The program can't see which sound a socket plays. That is why step 3 of the [order below](#the-order-of-plugging) tests it with a tone, each time the mixer is built up.

### Linux

- Behringer names only macOS and Windows. On a Mac the card needs no driver, so it speaks the common language of USB sound cards, and Linux knows that language.
- The Linux of the Raspberry Pi has an entry [for this card by name](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/sound/usb/quirks.c) (`1397:0509`). It ties the outputs to the pace of the inputs. **For the program:** in and out must use the same block and the same number of blocks ([`pcm.c`, `hw_rule_period_size_implicit_fb` and `hw_rule_periods_implicit_fb`](https://github.com/raspberrypi/linux/blob/rpi-6.18.y/sound/usb/pcm.c)). That is also why one clock counts for all eight [read in the code].
- [One owner tested it on a PC with Linux in 2020](https://discourse.ardour.org/t/behringer-umc204hd-and-umc404hd/104756): 4 ways in, 4 ways out, and about an hour without a gap with three blocks of 64. Two blocks of 64 sometimes had gaps.
- **Nobody that we found used it on a Raspberry Pi 5.** That needs the first try.

## Way 2: a network cable for each player

The player sends its numbers over a network cable. Every Raspberry Pi 5 has [a network socket](https://www.raspberrypi.com/products/raspberry-pi-5/), but the mixer needs two, so a small switch joins the cables.

<!-- cables of way 2 -->

| No. | Cable | From | To | Carries |
| --- | --- | --- | --- | --- |
| 1 | Power of the computer | One power strip (wall plug) | Computer of the mixer: USB-C, for power only (USB-C) | power |
| 2 | Power of the switch | One power strip (wall plug) | Network switch, 5 sockets (round power plug) | power |
| 3 | Sound card to computer | Sound card: USB (USB-B) | Computer of the mixer: USB 2, lower (USB-A) | sound, as numbers |
| 4 | Headphones | Sound card: PHONES (jack 6.3 mm) | Your headphones (jack 6.3 mm) | sound, as a voltage |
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
| Cable 1, power of the computer | nothing | nothing |
| Cable 2, power of the switch | nothing | nothing |
| Cable 3, sound card to computer | nothing | nothing |
| Cable 4, headphones | A and B | nothing |
| Cable 5, room | nothing | A and B |
| Cable 6, player a | B | B |
| Cable 7, player b | A | A |
| Cable 8, switch to computer | nothing | nothing |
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
| Program | The mixer's sound exists. Its adapter for live inputs is small | A sender in the player, a receiver and the correction in the mixer. None exists |
| A CDJ, a phone or any other mixer | Works | Doesn't work. It needs red and white sockets anyway |
| Delay from a press to the sound | About 26 to 37 ms [calculated] | About 20 ms [calculated, with a store of 5 ms as a guess] |
| Sound quality | Two more changes between numbers and voltage | The numbers arrive as they are, apart from the correction |
| Hum between the boxes | Possible: all boxes share the ground of the cables | Not over this cable: a network socket passes the signal through a small transformer. The cable must have no metal shield (U/UTP) |
| The mixer knows that a player is gone | No | Yes |
| It can also carry | Nothing | The tempo for the echo, and later the library of the other player |
| In the player | Needs its sound card | The sound card could go, but then the player can't play into anything else |

**Our advice:** build way 1 first. It uses the sockets that the [player's plan](../../ROADMAP.md) already has, it takes any other source, and it needs the least new program. A network cable can come later beside it, for the tempo. If the delay turns out to be too long, way 2 is one of the two answers. The other one is a sound card on the pins of the computer.

How the delay was counted, at 48,000 and with blocks of 128 in the mixer: one block to come in (2.7 ms), one to be mixed (2.7), the way out of a USB card (7.7, the figure that we calculated for the player's test card), and the mixer's limiter (1.5). Together 14.6 ms. The player adds 11 to 22 ms with its test card. **None of this is measured.**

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
| First try, with the computer of the first player | **€109.30** | Behringer UMC404HD, Cordial EU 1 PC, the sssnake YPK2030, the sssnake SRR2010 |  |
| Way 1: red and white cables, with its own computer | **€302.80** | Raspberry Pi 5, Official 27 W supply, Official Active Cooler, Official microSD, Behringer UMC404HD, Cordial EU 1 PC, the sssnake YPK2030, the sssnake SRR2010 |  |
| Way 2: network cables, with its own computer | **€287.80** | Raspberry Pi 5, Official 27 W supply, Official Active Cooler, Official microSD, Behringer UMC204HD, the sssnake SRR2010, TP-Link LS1005G, 3 x Network cable | shipping from LDLC. The program that sends the sound doesn't exist |
| Way 1 later, inside a box: two boards on the computer | **€346.40** | Raspberry Pi 5, Official 27 W supply, Official Active Cooler, Official microSD, HiFiBerry DAC8x, HiFiBerry ADC8x, Behringer HA400, 3 x the sssnake YRK2015 | shipping from HiFiBerry, and a cable from a small jack to the stereo jack 6.3 of the amplifier |

<!-- /baskets -->

Not in any sum: the players, the speakers, the headphones, knobs and sliders, and a box. Kubii ships for free from €75, Thomann from €69.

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
| the sssnake SRR2010, two RCA to two RCA, 1 m | €3.85 | [Thomann](https://www.thomann.fr/the_sssnake_cck1.htm) | in stock |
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

## The order of plugging

The outputs come before the players, and the headphones before the speakers. So a mistake is heard as a quiet tone, and never as a loud track in the room.

<!-- steps -->

| Step | Plug in | Do | Go on when |
| --- | --- | --- | --- |
| 1. Set the card before anything has power | nothing new | +48 V off. LINE for the four inputs. MIX all the way to PB. MONITOR pressed, so on B. The four GAIN knobs, PHONES and the speakers all the way down. | Look at each one twice. The program can't see these switches. |
| 2. Computer and card | 1, 2, 3 | Plug in the supply of the card, then its USB cable, then the supply of the computer. | Linux finds one card with 4 ways in and 4 ways out. The lamp +48 V stays dark. |
| 3. Your headphones | 4 | Hold them in your hand, not on your ears. A quiet test tone goes to output 3, then 4, then 1 and 2. | 3 is the left ear, 4 the right ear. 1 and 2 are silent. If you hear 1 and 2, MONITOR is on A. |
| 4. The room | 5 | Plug the cable in while the speakers are off. Switch them on last, turned down. The same tone again. | 1 is the left speaker, 2 the right one. 3 and 4 are silent in the room. |
| 5. Player A | 6 | Both sliders closed. Player A plays a test tone. Turn up GAIN 1 and 2 until both show the same number. | Only inputs 1 and 2 move. White moves 1, red moves 2. |
| 6. The other source | 7 | The same with a phone or the Mac, and GAIN 3 and 4. | Only inputs 3 and 4 move. |
| 7. Now pull one out | nothing new | Both sources play, both sliders up, Cue on B, speakers low. Pull out cable 6. Put it back. Then cut the power of player A. Then the same with B. | The other source never stops, in the room and in the headphones. Write down every click and hum. |

<!-- /steps -->

Repeat steps 1 and 3 each time the mixer is built up again. They take a minute, and they are the only guard against the two switches.

## What only real parts can say

1. Whether the card runs on a Raspberry Pi 5 without a gap, with blocks of 128, in and out at once, for 2 hours.
2. The real delay, from a press on the player to the sound in the room and in the headphones.
3. The click and the hum when a cable comes out with its slider up, and when a player loses its power.
4. Whether `PLAYBACK OUTPUTS A` stay clean when `MIX` is turned. The guide only speaks of `MAIN OUT` and the headphones.
5. How much of the headphones reaches the room inside the card. The program leaks nothing, but wires can.
6. Whether the headphones are loud enough next to loud speakers.
7. Hum with everything on one power strip, and with the players on another one.

## For the owner

- How much may the first mixer cost? The first try needs €109.30 and the computer of the first player.
- Should a guest be able to plug a CDJ into it? Then the red and white sockets stay for good.

## How this was checked

`bun hardware/mixer/check.ts` follows each sound from its socket to each ear, and each clock. It takes away every cable and every box in turn, and puts 15 mistakes into the plan on purpose, to see that it finds them. The lists on this page, the drawing and `channels.json` are made from [`plan.ts`](plan.ts) with `--write`. **It checks the plan. It knows nothing about real parts.**
