import { expect, test } from "bun:test";
import { type AgentEvent, buildState, STALE_AFTER, STEPS } from "./state";
import { parseEvents } from "./store";

const NOW = 1_000_000_000;
const EMPTY = { planned: [], cards: [] };

function event(name: string, more: Partial<AgentEvent> = {}): AgentEvent {
  return { time: NOW, event: name, session: "s1", ...more };
}
const waits = (...events: AgentEvent[]) => buildState(events, EMPTY, NOW).needsYou.map((w) => w.text);

const bash = { tool: "Bash", key: "k1", text: "Run tests" };

test("a permission prompt is shown until its tool call finishes", () => {
  const asked = [event("PreToolUse", bash), event("PermissionRequest", bash)];
  expect(waits(...asked)).toEqual(["Bash: Run tests"]);
  expect(waits(...asked, event("PostToolUse", bash))).toEqual([]);
  expect(waits(...asked, event("PostToolUseFailure", bash))).toEqual([]);
});

test("another tool call finishing does not clear a prompt", () => {
  expect(waits(event("PermissionRequest", bash), event("PostToolUse", { tool: "Read", key: "k2" }))).toHaveLength(1);
});

test("a denied prompt is cleared by the end of the batch or of the turn", () => {
  for (const end of ["PostToolBatch", "Stop", "Interrupt", "UserPromptSubmit", "SessionEnd"]) {
    expect(waits(event("PermissionRequest", bash), event(end))).toEqual([]);
  }
});

test("a question is shown once, even with a permission request too", () => {
  const ask = { tool: "AskUserQuestion", key: "q", text: "Which one?" };
  expect(waits(event("PreToolUse", ask), event("PermissionRequest", ask))).toEqual(["AskUserQuestion: Which one?"]);
});

test("parallel agents do not clear each other", () => {
  const sub = event("PermissionRequest", { ...bash, agent: "a1", agentType: "Explore" });
  expect(waits(sub, event("PostToolUse", bash), event("Stop"))).toHaveLength(1);
  expect(waits(sub, event("SubagentStop", { agent: "a1" }))).toEqual([]);
  expect(waits(sub, event("SessionEnd"))).toEqual([]);
});

test("silent agents are stale, but keep their prompt", () => {
  const state = buildState([event("PermissionRequest", bash)], EMPTY, NOW + STALE_AFTER);
  expect(state.agents[0]).toMatchObject({ stale: true, waiting: true });
  expect(state.needsYou).toHaveLength(1);
});

test("a question from the loop needs the user", () => {
  const card = { feature: "let", status: "in_progress" as const, step: 3, startedAt: 1, startSha: "x", ask: { text: "Which layout?", since: 2 } };
  expect(buildState([], { planned: [], cards: [card] }, NOW).needsYou).toEqual([{ who: "let", text: "Which layout?", since: 2 }]);
});

test("a card has the steps of its own loop", () => {
  const card = { feature: "let", status: "in_progress" as const, step: 1, startedAt: 1, startSha: "x" };
  const steps = (more: object) => buildState([], { planned: [], cards: [{ ...card, ...more }] }, NOW).inProgress[0].steps;
  expect(steps({})).toEqual(STEPS.wasm);
  expect(steps({ loop: "wasm" })).toEqual(STEPS.wasm);
  expect(steps({ loop: "wat" })).toEqual(STEPS.wat);
});

test("malformed event lines are skipped", () => {
  expect(parseEvents(`${JSON.stringify(event("Stop"))}\n{"time":1,"ev\nnull\n\n`)).toHaveLength(1);
});
