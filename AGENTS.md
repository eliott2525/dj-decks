# Working on this project

The owner is building DJ decks from zero and learning everything on the way. This file is for any AI agent or person helping.

## Start here

1. Read [STATE.md](STATE.md): the current chapter and the next step.
2. Read [DECISIONS.md](DECISIONS.md): what is settled and what is open.
3. Open the current chapter in `chapters/`.

Run `git fetch origin main` and `bun run records` before editing and again before handoff. The local report uses cached refs. It cannot see another machine’s unpushed work or messages. Compare the private handoff and any available second checkout, including unsent changes. Inspect changes to STATE.md, DECISIONS.md and the relevant spec on active branches and in open pull requests. Check for pending evidence from other worktrees and the private project if available. Compare commit IDs even when the branch names match. Say which sources were unavailable. Treat a disagreement as unresolved and continue independent work.

## Record changes as they happen

- Do this even in a discussion without code. Record an explicit choice the same day. Give it a stable topic name, date, scope, reason and link to the affected spec or test. Close the matching open question. Move a replaced choice to Replaced with the date and reason. Keep an owner's preference distinct from an implementation choice.
- Keep suggestions and trials labelled as proposals. A question, a drawing or silence cannot approve a design. Preserve conflicting evidence. Ask the owner only for unresolved preferences or required approval.
- Record a result in the relevant chapter or spec with the exact revision, method, observation, limitation and next check. Record a failure as promptly as a pass. Separate calculations, simulations, physical tests and owner acceptance. Link the evidence instead of repeating it.
- Recheck dependent specifications, software, hardware, price assumptions and instructions. Identify each mismatch that remains. If the next action changes, rewrite STATE.md. Keep private details out of the public record.
- When several agents work together, one coordinator writes the shared state and decision log. Workers return their evidence and proposed changes immediately. The coordinator re-reads both files before editing and compares with the latest main before integration. No worker overwrites another team's update.
- Report the record path and revision at handoff. Distinguish local, pushed, merged and installed work. If the record is pending, explain why. Never claim an unmerged change is available to every agent. Honour explicit read-only requests.

Use one permanent, unique topic ID per choice. In the Decided table end the reason with `<a id="topic-name"></a>`. Link directly to it from affected documents, as in the [panel decision](DECISIONS.md#panel-size). For a replacement, keep the old ID, date and choice under Replaced. Start the last column with the replacement date. Make its first internal link point to the new ID. Give the new choice its own ID. Update the linked documents in the same change. The checks catch structural conflicts. Read the actual wording for changes in meaning.

Give each question in Still open a topic ID at the end of its first cell. Keep it when clarifying the question. When the question is settled, move its ID to the dated answer in Decided. This keeps links working and makes a dropped question visible in review.

If working on an older checkout, read the current instructions from main first. Keep simulations and unfinished trials on their own branches until tested against main. If a conversation produces a choice without code, the decision and affected records are the work. Finish the same handoff.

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
3. Include a Markdown record in each changed component or add a link to that component in the decision log, state or chapter. Run `bun run check` and `bunx tsc -p .`. Reconcile failures before merging. Review proposals, pending trials and evidence with the coordinator.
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
