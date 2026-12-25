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
| `board/MIXER.md` | The same for the second board, behind the mixer's knobs, with its messages, pins and parts | Read it before touching `board/mixer-*` or `mixer/panel`. What a knob does in the mixer stands in `mixer/SPEC.md` |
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

## Where builds and tests run

Take the first that fits:

1. **A rented machine**, for a build, a test or a browser test of files you are still changing. On the owner's server: `boat-run cargo test --locked`, from the folder you are in. Elsewhere, skip this one.
2. **GitHub**, for committed code: every test before a merge, long runs, and all work that needs a Mac. Each part has a script (`engine/github-test.sh`, `library/github-test.sh`, `mixer/github-test.sh`, `screen/github-test.sh`). For the Mac app, push to a branch `export-check/...`, as explained at the top of [`decks-prep.yml`](.github/workflows/decks-prep.yml).
3. **The owner's server**, for checks under a minute and for measuring time. Times from the other two mean nothing.

If you lead a team, put these three lines in every brief before it starts.

## Rules

- A test counts as passed after it was really run. Write down what was measured.
- Ask the owner before buying anything.
- This repo is public. No private conversations, email addresses, personal music, or addresses of private machines.
- One branch and one pull request per piece of work. `main` always passes the check.
