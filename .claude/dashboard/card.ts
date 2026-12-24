// Moves cards on the dashboard. Used by the wasm-loop skill.
import type { Card, Commit } from "./state";
import { readBoard, writeBoard } from "./store";

const USAGE = `Usage: bun .claude/dashboard/card.ts <command>
  list                                show the board
  plan <lesson>...                    add lessons to Planned
  unplan <lesson>...                  remove lessons covered by another pass
  start <feature> [--lesson <lesson>] start a pass
  step <1-5>                          set the loop step of the current pass
  ask <question>                      show that the pass is waiting for the user
  done                                finish the current pass
  drop                                abandon the current pass`;

function fail(message: string): never {
  console.error(message);
  process.exit(1);
}

function git(...args: string[]): string {
  const result = Bun.spawnSync(["git", ...args], { cwd: import.meta.dir });
  if (!result.success) fail(`git ${args[0]} failed: ${result.stderr.toString().trim()}`);
  return result.stdout.toString().trim();
}

function commitsSince(sha: string): Commit[] {
  const log = git("log", "--reverse", "--format=%h %s", `${sha}..HEAD`);
  return log.split("\n").filter(Boolean).map((line) => {
    const space = line.indexOf(" ");
    return { sha: line.slice(0, space), subject: line.slice(space + 1) };
  });
}

const [command, ...args] = process.argv.slice(2);
const board = readBoard();
const active = board.cards.find((card) => card.status === "in_progress");

function current(): Card {
  if (!active) fail("No pass is in progress. Run `start` first.");
  delete active.ask;
  return active;
}

switch (command) {
  case "list":
    break;
  case "plan":
    if (args.length === 0) fail(USAGE);
    for (const lesson of args) {
      if (!board.planned.includes(lesson)) board.planned.push(lesson);
    }
    break;
  case "unplan":
    for (const lesson of args) {
      if (!board.planned.includes(lesson)) fail(`"${lesson}" is not planned.`);
    }
    board.planned = board.planned.filter((lesson) => !args.includes(lesson));
    break;
  case "start": {
    const flag = args.indexOf("--lesson");
    const lesson = flag >= 0 ? args[flag + 1] : undefined;
    const feature = (flag >= 0 ? args.slice(0, flag) : args).join(" ");
    if (!feature || (flag >= 0 && !lesson)) fail(USAGE);
    if (active) fail(`"${active.feature}" is still in progress. Run \`done\` or \`drop\` first.`);
    board.planned = board.planned.filter((other) => other !== lesson);
    board.cards.push({
      feature,
      lesson,
      status: "in_progress",
      step: 1,
      startedAt: Date.now(),
      startSha: git("rev-parse", "HEAD"),
    });
    break;
  }
  case "step":
    if (!/^[1-5]$/.test(args[0] ?? "")) fail(USAGE);
    current().step = Number(args[0]);
    break;
  case "ask":
    if (args.length === 0) fail(USAGE);
    current().ask = { text: args.join(" "), since: Date.now() };
    break;
  case "done": {
    const card = current();
    card.commits = commitsSince(card.startSha);
    card.status = "done";
    card.finishedAt = Date.now();
    break;
  }
  case "drop": {
    const card = current();
    board.cards = board.cards.filter((other) => other !== card);
    if (card.lesson) board.planned.unshift(card.lesson);
    break;
  }
  default:
    fail(USAGE);
}

if (command !== "list") writeBoard(board);

const now = board.cards.find((card) => card.status === "in_progress");
console.log(`Planned: ${board.planned.join(", ") || "none"}`);
console.log(`In progress: ${now ? `${now.feature} (step ${now.step})` : "none"}`);
console.log(`Done: ${board.cards.filter((card) => card.status === "done").length}`);
