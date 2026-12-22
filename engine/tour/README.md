# The page "Inside the engine"

One page that explains the whole sound engine: first the parts, then one block of sound, then each hard problem, the trade-offs, the tests and what came from others. `site/build.ts` turns this folder into `inside-the-engine.html`.

**It is a snapshot of 22 December 2026.** The rules and the measures live in [SPEC.md](../SPEC.md) and in the [notes](../notes/00-testing-and-design.md). When a step changes them, update `facts.js` and `page.html`.

| File | Holds |
|---|---|
| `page.html` | The text |
| `facts.js` | The words and numbers inside the drawings |
| `figures.js`, `canvas.js` | The drawings |
| `player.js`, `sound.js` | The deck you play, the way from your hand to the engine, and the songs |
| `music.js` | The music when there are no songs. It is calculated |
| `deck.js`, `deck.wasm` | The engine itself |
| `web.rs` | The few functions between the page and the engine |

## The songs

Songs belong to other people, so this repo holds none. The page looks for `../private/dj-songs/songs.json` next to the website. Each song there has `file`, `title`, `artist`, `bpm`, `first` (the time of a beat, in seconds) and `loop` (the beat where the loop drawing starts). The file must begin on the first beat of a bar. Without that folder, the page plays the calculated track.

## The engine in the page

`deck.wasm` is our Rust engine, compiled for the browser. It is `engine/core` from commit `85f0724` (step 4) with the key lock from commit `bd11942` (step 3), and `LOOP_MS` set to 10 as decided after the blind test. These commits aren't in `main` yet. The browser takes the place of the `live` part: it gives each press its moment.

To build it again, make a crate with `web.rs` as its library (`crate-type = ["cdylib"]`, with `deck-core` and `stretch-own`), and run `cargo build --release --target wasm32-unknown-unknown` with `-C target-feature=+simd128`.
