---
name: wat-loop
description: Run one pass of the WAT generation loop - an agent writes the next small task from the stages of the WAT design, a second agent implements it in small commits, then the result is verified and recorded. Use when asked to continue generating real WebAssembly text from WasmOp or to implement wat_implementations.md.
---

# WAT generation loop

One pass implements one small task of the design in
`compiler-core/src/webassembly/wat_implementations.md`, following its stages in order.
`/wat-loop` runs one pass. `/loop /wat-loop` keeps going until it is blocked.

You coordinate. One agent writes the task and another implements it. They work in the same
working tree, so run only one at a time and don't edit files while one is running.

Before starting, read the design and `compiler-core/src/webassembly/PROGRESS.md`, and
check that the branch is `wasm_target_gen`. Then run `card.ts list`:

- **No pass in progress:** the working tree must be clean. If it isn't, stop and ask.
- **A pass in progress** was left by an earlier session. Continue it from its task file,
  its commits and what is uncommitted. If you can't tell that a change belongs to the
  task, stop and ask.

## Dashboard

The user follows the loop at http://localhost:3000. Only you move the cards, not the
agents. Run these from the repository root, each as its own command:

    bun .claude/dashboard/card.ts list
    bun .claude/dashboard/card.ts plan "<task>" "<task>"
    bun .claude/dashboard/card.ts unplan "<task>"
    bun .claude/dashboard/card.ts start "<task>" --loop wat
    bun .claude/dashboard/card.ts step <2-5>
    bun .claude/dashboard/card.ts ask "<question>"
    bun .claude/dashboard/card.ts done

- `start` before the task is written, which is step 1. `step` when entering each later
  step, also when going back to an earlier one.
- `ask` before stopping to ask the user. The next command clears it.
- `done` after the last commit of the pass, since it records the commits.

## 1. Write the task

When nothing is planned for the current stage, split what is left of it into small tasks
and `plan` them in the order they build on each other. Start each name with the number of
its stage, such as "3: Allocate and free blocks". Then `start` the first one.

Give a new `general-purpose` agent the name of the task and its stage. It studies the design
and the code, changes nothing in the repository, and writes the task to
`.claude/dashboard/.state/task.md`, replacing the previous one. That file is not committed.
It contains:

- **Goal**, and the sections of the design it covers
- **What exists**: files and functions to use or change, with their paths
- **What to change**, and what is out of scope
- **Tests** that prove it works, with the output they should give
- **Commits**: a suggested split
- **Open questions**: gaps or mistakes found in the design, and any file that has to
  change outside those allowed by `CLAUDE.md`, with the exact change

The project must work after the task, and the task must fit in a few commits that are easy
to review. If it doesn't, the agent writes only the first part and reports the rest, which
you `plan`.

## 2. Check the task

Compare the task file with the design and the code it refers to. Correct it where needed.

- A gap in the design with one sensible answer: decide it, and add it to the design in a
  commit of its own.
- Anything listed under "Stop and ask when": ask now, before any code is written. Write
  the answer in the task file, so that the implementing agent knows what is approved.

## 3. Implement it

Give a second new `general-purpose` agent the path of the task file, and tell it to read
`CLAUDE.md` and the sections "Commits" and "Stop and ask when" of this skill first. It
writes the code and the tests, and commits as it goes. It must not start agents, move
cards or ask the user. When it is blocked, it stops and reports why.

`cargo-insta` is not installed: run the test, read the `.snap.new` file, and accept it with
`INSTA_UPDATE=always` only when it is right.

## 4. Verify

Don't rely on the report of the agent:

- Read every commit of the pass, and compare them with the task and the design.
- Check that `git status` is clean and only allowed or approved files changed.
- Run `cargo check --workspace` and `cargo test -p gleam-core webassembly`.
- Check that the tests of the task exist, and test what the task says.

Send problems to the same agent with `SendMessage`, and verify again. Fixes are new
commits. If the agent is gone, give a new one the task file and the problems.

## 5. Record

- Update "WAT generation" in `PROGRESS.md`: what works now, and decisions that are not in
  the design. Remove notes there that are no longer true.
- Update the design if something was done differently.
- Commit, then mark the card as `done`.

When a stage is complete, also run `cargo test -p gleam-core` and what the "Verification"
section of the design asks for at that point, and fix what fails. Then mark the stage as
done in `PROGRESS.md`. The next pass starts the next stage.

The loop ends when all stages are done and everything under "Verification" in the design
has been checked.

## Commits

- Commit whenever there is enough for one meaningful change, not only at the end.
- Keep each commit small and about one thing, so a human can review it easily. Refactoring
  gets its own commits.
- Every commit must compile and pass the tests. Before each one, run
  `cargo check --workspace` and `cargo test -p gleam-core webassembly`.
- Commit everything in the working tree, so that what was checked is what is committed.
  Don't write the next change before the current one is committed.
- Commit only to `wasm_target_gen`. Never push or merge.

## Stop and ask when

Show the question on the dashboard with `ask`, ask it in the conversation, and end the
loop without scheduling another pass, when:

- a file outside those allowed by `CLAUDE.md` has to change. Show the exact change. The
  design lists the known cases under "Files", in stages 1 and 6. Approval covers only the
  change that was shown.
- a decision in the design turns out to be wrong, or a gap has several reasonable answers
- the task still fails after three different fixes
- an older snapshot changes in a way the task doesn't explain

Otherwise keep going. Don't stop to have finished work reviewed.
