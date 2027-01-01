# DJ decks

Building a DJ setup from zero, in the open: two standalone players and a digital mixer that work without a laptop.

![Two players and a mixer. Dashed parts are not built yet](site/decks.svg)

[Explore the decks in 3D](https://eliott2525.github.io/dj-decks/) · [See the player from above](https://eliott2525.github.io/dj-decks/#player)

[Current build, test results and next step](STATE.md) · [Decisions and open questions](DECISIONS.md)

## The plan

1. Write the player software.
2. Put it in one real player with buttons, a wheel and a screen.
3. Build the mixer.
4. Build the second player and play a full set.
5. Give it clean electronics and an aluminium case.

The [roadmap](ROADMAP.md) splits this into 14 chapters. Each one has something to learn, something to build and a test to pass.

## Find your way

| You want | Open |
|---|---|
| The current step | [STATE.md](STATE.md) |
| The whole path | [ROADMAP.md](ROADMAP.md) |
| What we chose, and why | [DECISIONS.md](DECISIONS.md) |
| The lessons | [chapters/](chapters) |
| To help, as a person or an AI agent | [AGENTS.md](AGENTS.md) |

## Run the website

The website is generated from the files above. You need [Bun](https://bun.sh).

```sh
bun install
bun run build
```

Then open `dist/index.html`.

## Licence

[MIT](LICENSE)
