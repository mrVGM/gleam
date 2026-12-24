// Where the dashboard keeps its data, and how the files are read and written.
import { appendFileSync, mkdirSync, readFileSync, renameSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { AgentEvent, Board } from "./state";

export const STATE_DIR = process.env.DASHBOARD_STATE_DIR ?? join(import.meta.dir, ".state");
export const EVENTS_FILE = join(STATE_DIR, "events.jsonl");
export const CARDS_FILE = join(STATE_DIR, "cards.json");
export const PID_FILE = join(STATE_DIR, "server.pid");
export const LOG_FILE = join(STATE_DIR, "server.log");

const MAX_EVENTS_BYTES = 2_000_000;
const KEPT_EVENTS = 2_000;

export function ensureStateDir() {
  mkdirSync(STATE_DIR, { recursive: true, mode: 0o700 });
}

function readOr(path: string, fallback: string): string {
  try {
    return readFileSync(path, "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return fallback;
    throw error;
  }
}

function replaceFile(path: string, content: string) {
  const temporary = `${path}.${process.pid}.tmp`;
  writeFileSync(temporary, content, { mode: 0o600 });
  renameSync(temporary, path);
}

export function readBoard(): Board {
  return JSON.parse(readOr(CARDS_FILE, '{"planned":[],"cards":[]}'));
}

export function writeBoard(board: Board) {
  ensureStateDir();
  replaceFile(CARDS_FILE, JSON.stringify(board, null, 2) + "\n");
}

/** Lines that are not valid events, such as a half-written one, are skipped. */
export function parseEvents(text: string): AgentEvent[] {
  return text.split("\n").flatMap((line) => {
    try {
      const event = JSON.parse(line);
      return event && typeof event.session === "string" ? [event] : [];
    } catch {
      return [];
    }
  });
}

export function readEvents(): AgentEvent[] {
  return parseEvents(readOr(EVENTS_FILE, ""));
}

export function appendEvent(event: AgentEvent) {
  ensureStateDir();
  appendFileSync(EVENTS_FILE, JSON.stringify(event) + "\n", { mode: 0o600 });
  if (statSync(EVENTS_FILE).size > MAX_EVENTS_BYTES) {
    const lines = readFileSync(EVENTS_FILE, "utf8").trimEnd().split("\n");
    replaceFile(EVENTS_FILE, lines.slice(-KEPT_EVENTS).join("\n") + "\n");
  }
}
