# Wasm loop dashboard

A read-only board showing the passes of the `wasm-loop` and `wat-loop` skills,
what the agents are doing and whether one is waiting for you. Prompts are answered in the
terminal, never here.

Open http://localhost:3000. The server starts with each Claude Code session.

    bun .claude/dashboard/server.ts        # start by hand
    bun .claude/dashboard/server.ts stop
    bun .claude/dashboard/card.ts          # list the commands that move cards
    bun test ./.claude/dashboard

- `card.ts` is run by the loops and writes the cards. The steps of each loop are named
  in `state.ts`.
- `hook.ts` is run by the hooks in `.claude/settings.json` and records activity.
- `state.ts` combines both, and `server.ts` serves the result.

Data is in `.state/`, which is not committed. Startup problems are logged in
`.state/server.log`. The server listens on all interfaces so that the host
machine can reach it: anyone who can reach port 3000 can read the board.

No hook fires when you answer a prompt, so after you approve a long command the
alert stays until that command ends.
