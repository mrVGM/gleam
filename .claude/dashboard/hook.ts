// Claude Code hook: records what an agent is doing for the dashboard.
//
// It must never affect the session, so it prints nothing and always exits 0.
// Only short descriptions are stored: no prompts, file contents, full commands
// or tool output.
import { spawn } from "node:child_process";
import { openSync } from "node:fs";
import { basename, join } from "node:path";
import { appendEvent, ensureStateDir, LOG_FILE } from "./store";

const MAX_TEXT = 200;

function describe(tool: string, input: Record<string, any>): string {
  switch (tool) {
    case "Bash":
      // The command itself may contain secrets, so only its program is kept.
      return input.description ?? String(input.command ?? "").trim().split(/\s/)[0] ?? "";
    case "Read":
    case "Edit":
    case "Write":
      return basename(String(input.file_path ?? ""));
    case "Agent":
      return input.description ?? "";
    case "Skill":
      return input.skill ?? "";
    case "AskUserQuestion":
      return (input.questions ?? []).map((q: any) => q.question).join(" / ");
    case "ExitPlanMode":
      return "a plan is ready for your review";
    default:
      return "";
  }
}

function startServer() {
  ensureStateDir();
  const log = openSync(LOG_FILE, "a", 0o600);
  spawn(process.execPath, [join(import.meta.dir, "server.ts")], {
    detached: true,
    stdio: ["ignore", log, log],
  }).unref();
}

try {
  const input = JSON.parse(await Bun.stdin.text());
  const tool: string | undefined = input.tool_name;
  const toolInput = input.tool_input ?? {};
  // The input of these two can change when the user answers.
  const keyInput = tool === "AskUserQuestion" || tool === "ExitPlanMode" ? "" : JSON.stringify(toolInput);

  if (typeof input.session_id === "string" && typeof input.hook_event_name === "string") {
    appendEvent({
      time: Date.now(),
      event: input.hook_event_name,
      session: input.session_id,
      agent: input.agent_id,
      agentType: input.agent_type,
      tool,
      key: tool && Bun.hash(tool + keyInput).toString(36),
      text: tool && String(describe(tool, toolInput)).slice(0, MAX_TEXT),
    });
    if (input.hook_event_name === "SessionStart") startServer();
  }
} catch {
  // A broken dashboard must not get in the way of the session.
}
process.exit(0);
