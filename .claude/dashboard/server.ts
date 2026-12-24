// The dashboard web server. Read-only: it shows the files in `.state/`.
//
//   bun .claude/dashboard/server.ts        start, unless it is already running
//   bun .claude/dashboard/server.ts stop   stop
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { buildState } from "./state";
import { ensureStateDir, PID_FILE, readBoard, readEvents } from "./store";

const PORT = Number(process.env.DASHBOARD_PORT ?? 3000);
const URL_BASE = `http://127.0.0.1:${PORT}`;

const HEADERS = {
  "cache-control": "no-store",
  "x-content-type-options": "nosniff",
  "content-security-policy":
    "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'",
};

/** The pid of the dashboard answering on the port, if there is one. */
async function runningPid(): Promise<number | undefined> {
  try {
    const response = await fetch(`${URL_BASE}/api/pid`, { signal: AbortSignal.timeout(1000) });
    const body = await response.json();
    return body.app === "wasm-dashboard" ? body.pid : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Only localhost and plain IP addresses are accepted. Otherwise a website could
 * point its own domain at this machine and read the board (DNS rebinding).
 */
function allowedHost(request: Request): boolean {
  try {
    const { hostname } = new URL(`http://${request.headers.get("host")}`);
    return hostname === "localhost" || /^\d+(\.\d+){3}$/.test(hostname) || hostname.startsWith("[");
  } catch {
    return false;
  }
}

function handle(request: Request): Response {
  if (!allowedHost(request)) return new Response("Forbidden host", { status: 403 });
  if (request.method !== "GET") return new Response("Method not allowed", { status: 405 });

  switch (new URL(request.url).pathname) {
    case "/":
      return new Response(Bun.file(join(import.meta.dir, "index.html")), { headers: HEADERS });
    case "/api/state":
      return Response.json(buildState(readEvents(), readBoard(), Date.now()), { headers: HEADERS });
    case "/api/pid":
      return Response.json({ app: "wasm-dashboard", pid: process.pid }, { headers: HEADERS });
    default:
      return new Response("Not found", { status: 404 });
  }
}

async function stop() {
  const pid = await runningPid();
  let recorded: number | undefined;
  try {
    recorded = Number(readFileSync(PID_FILE, "utf8"));
  } catch {}
  if (!pid || pid !== recorded) {
    console.log("The dashboard is not running.");
    return;
  }
  process.kill(pid);
  rmSync(PID_FILE, { force: true });
  console.log("Dashboard stopped.");
}

async function start() {
  try {
    // All interfaces, because the port is forwarded to the host machine.
    Bun.serve({ hostname: "0.0.0.0", port: PORT, development: false, fetch: handle });
  } catch (error) {
    if (await runningPid()) {
      console.log(`Already running at http://localhost:${PORT}`);
      return;
    }
    console.error(`${new Date().toISOString()} Could not start on port ${PORT}: ${error}`);
    process.exit(1);
  }
  ensureStateDir();
  writeFileSync(PID_FILE, String(process.pid), { mode: 0o600 });
  console.log(`Dashboard running at http://localhost:${PORT}`);
}

await (process.argv[2] === "stop" ? stop() : start());
