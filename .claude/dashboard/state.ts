// Turns the recorded cards and hook events into what the page shows.

export type AgentEvent = {
  time: number;
  event: string;
  session: string;
  /** Set only for subagents. */
  agent?: string;
  agentType?: string;
  tool?: string;
  /** Identifies one tool call, to match a prompt with its result. */
  key?: string;
  text?: string;
};

export type Commit = { sha: string; subject: string };

/** The steps of a pass, for each loop skill. */
export const STEPS = {
  wasm: ["Pick a sample", "Simplify it", "Implement", "Check the output", "Save the result"],
  wat: ["Write the task", "Check the task", "Implement", "Verify", "Record"],
};

export type Loop = keyof typeof STEPS;

export type Card = {
  feature: string;
  /** Cards without one are from the wasm loop. */
  loop?: Loop;
  lesson?: string;
  status: "in_progress" | "done";
  step: number;
  startedAt: number;
  startSha: string;
  finishedAt?: number;
  commits?: Commit[];
  ask?: { text: string; since: number };
};

export type Board = { planned: string[]; cards: Card[] };

type Wait = { key: string; text: string; since: number };

type Agent = {
  id: string;
  session: string;
  name: string;
  action: string;
  lastSeen: number;
  waits: Wait[];
};

export const STALE_AFTER = 30 * 60_000;
export const FORGET_AFTER = 24 * 60 * 60_000;

/** Tools that always wait for the user, without a permission prompt. */
const ASKING_TOOLS = new Set(["AskUserQuestion", "ExitPlanMode"]);

function label(event: AgentEvent): string {
  const tool = event.tool ?? "a tool";
  return event.text ? `${tool}: ${event.text}` : tool;
}

export function agentsFrom(events: AgentEvent[]): Agent[] {
  const agents = new Map<string, Agent>();

  for (const event of events) {
    const id = event.agent ? `${event.session}/${event.agent}` : event.session;

    if (event.event === "SessionEnd") {
      for (const agent of agents.values()) {
        if (agent.session === event.session) agents.delete(agent.id);
      }
      continue;
    }
    if (event.event === "SubagentStop") {
      agents.delete(id);
      continue;
    }

    let agent = agents.get(id);
    if (!agent) {
      const name = event.agent
        ? `Subagent ${event.agentType ?? ""}`.trim()
        : `Session ${event.session.slice(0, 8)}`;
      agent = { id, session: event.session, name, action: "Starting", lastSeen: 0, waits: [] };
      agents.set(id, agent);
    }
    agent.lastSeen = event.time;

    const wait = () => {
      const key = event.key ?? "";
      if (!agent.waits.some((other) => other.key === key)) {
        agent.waits.push({ key, text: label(event), since: event.time });
      }
    };

    switch (event.event) {
      case "SessionStart":
        agent.action = "Idle";
        agent.waits = [];
        break;
      case "PreToolUse":
        agent.action = label(event);
        if (event.tool && ASKING_TOOLS.has(event.tool)) wait();
        break;
      case "PermissionRequest":
        wait();
        break;
      case "PostToolUse":
      case "PostToolUseFailure":
        agent.waits = agent.waits.filter((other) => other.key !== event.key);
        break;
      case "UserPromptSubmit":
      case "SubagentStart":
      case "PostToolBatch":
        agent.action = "Thinking";
        agent.waits = [];
        break;
      // These end the turn of this agent only: a background subagent can still
      // be waiting for an answer.
      case "Stop":
      case "StopFailure":
      case "Interrupt":
        agent.action = "Idle";
        agent.waits = [];
        break;
    }
  }
  return [...agents.values()];
}

export function buildState(events: AgentEvent[], board: Board, now: number) {
  const agents = agentsFrom(events).filter((agent) => now - agent.lastSeen < FORGET_AFTER);
  const inProgress = board.cards.filter((card) => card.status === "in_progress");

  const needsYou = [
    ...inProgress.flatMap((card) =>
      card.ask ? [{ who: card.feature, text: card.ask.text, since: card.ask.since }] : [],
    ),
    ...agents.flatMap((agent) =>
      agent.waits.map(({ text, since }) => ({ who: agent.name, text, since })),
    ),
  ].sort((a, b) => a.since - b.since);

  return {
    needsYou,
    agents: agents.map(({ id, name, action, lastSeen, waits }) => ({
      id,
      name,
      action,
      lastSeen,
      waiting: waits.length > 0,
      stale: now - lastSeen >= STALE_AFTER,
    })),
    planned: board.planned,
    inProgress: inProgress.map((card) => ({ ...card, steps: STEPS[card.loop ?? "wasm"] })),
    done: board.cards
      .filter((card) => card.status === "done")
      .sort((a, b) => (b.finishedAt ?? 0) - (a.finishedAt ?? 0)),
  };
}
