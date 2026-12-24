# Working on this project

The owner is building DJ decks from zero and learning everything on the way. This file is for any AI agent or person helping.

## Start here

1. Read [STATE.md](STATE.md): the current chapter and the next step.
2. Read [DECISIONS.md](DECISIONS.md): what is settled and what is open.
3. Open the current chapter in `chapters/`.

Don't rely on an old chat. If it isn't in these files, it isn't decided.

## One place for each thing

| File | Holds | Rule |
|---|---|---|
| `STATE.md` | Where we are, the next step, what we wait for | Rewrite it. Never let it grow past 40 lines |
| `ROADMAP.md` | The 14 chapters and the test that ends each one | Change it only when the owner agrees |
| `DECISIONS.md` | Every choice, with its date and reason | Add a line the same day |
| `chapters/NN-name/` | The lesson, what we built, what we measured | Write it when we reach it, never in advance |
| `engine/SPEC.md` | What the sound engine must do, how we test it and who builds what | Read it before touching `engine/`. Change it when a step teaches us something |
| `board/SPEC.md` | What the button board tells the player, and what counts as a press | Read it before touching `board/`. The pin table is in the code, not here |
| `site/` | The code that turns these files into the website | It holds no facts of its own |

Never copy a fact into a second file. Link to it.

## Before you finish

1. Update `STATE.md`.
2. Add any new decision to `DECISIONS.md`.
3. Run `bun run check`.
4. Commit these files together with the work.

## Writing a chapter

- One question, answered in the first lines.
- One main drawing that people can play with.
- Teach first, then ask for the decision.
- Explain a new word once, where it is first needed. Use short sentences and plain facts. No metaphors.
- End with the decision and the test from the roadmap.
- Put a picture as `name.svg` for GitHub. If `name.html` sits next to it, the website shows that interactive version instead.

## Rules

- A test counts as passed after it was really run. Write down what was measured.
- Ask the owner before buying anything.
- This repo is public. No private conversations, email addresses, personal music, or addresses of private machines.
- One branch and one pull request per piece of work. `main` always passes the check.
