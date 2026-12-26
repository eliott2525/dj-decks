# The button board

The program for the small board behind the buttons, and everything the player needs to understand it. A proposal for chapters 6 and 7: **no real button has been pressed yet**, all hands in here are pretended.

[SPEC.md](SPEC.md) says what the messages mean and what counts as a press.

The mixer's knobs have a second board, described in [MIXER.md](MIXER.md). It uses the same rules and much of the same code.

## Look at it without any part

In this folder, with Rust:

```sh
cargo run -p board-tapes --bin replay recordings/cable-out-while-cue.tape
cargo run -p board-tapes --bin replay recordings/nine-unseen.tape
```

Each prints what a player does with the messages, in words. The first shows a held Cue that is let go when the cable comes out. The second shows the error after nine changes that nobody saw.

`cargo test` runs all tests, about a minute.

The program itself also runs in an emulated Pico 2, a program that pretends to be the chip. The check on GitHub does that for every change, and keeps what came out of the pretended USB port as `emulated.tape`.

## Put it on a Pico 2

Every pull request that touches this folder builds the program. The file `board.uf2` is in the artifact `button-board` of the check. Or build it here:

```sh
rustup target add thumbv8m.main-none-eabihf
cd firmware && cargo build --release && cd ..
cargo run -p board-tapes --bin uf2 firmware/target/thumbv8m.main-none-eabihf/release/board target/board.uf2
```

1. Hold the button BOOTSEL on the Pico while you plug its cable into a computer. A stick named `RP2350` appears.
2. Copy `target/board.uf2` onto it. The stick disappears, and the program runs.
3. On Linux, `lsusb` now shows `1209:0001`.

Without any wire, no button is down, and the tempo means nothing. To try one button, join its pin to a pin marked GND for a moment. [The drawing of the pins](pins.svg) shows where.
