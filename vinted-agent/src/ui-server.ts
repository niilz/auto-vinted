#!/usr/bin/env node
import { execFile, spawn, type ChildProcess } from "node:child_process";
import { randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import type { WatchHandle } from "@earendil-works/chord/watch";
import {
  AssistantEntry,
  type ConversationView,
  type DocumentWatch,
  UserEntry,
} from "@earendil-works/pi-durable";
import { assertProtocol } from "./resume.js";
import {
  assertReadyEmptyForm,
  type DraftUiState,
  VintedSession,
  type VintedSessionOptions,
} from "./session.js";
import { renderStudioHtml } from "./ui-page.js";
import { defaultRunner, formatRunOutput } from "./vinted-extension.js";

const execFileAsync = promisify(execFile);

// ==============================================================================
// Constants & Limits
// ==============================================================================

const DEFAULT_PORT = 4720;
const MAX_BRIDGE_PROXY_BYTES = 12 * 1024 * 1024;
const DEFAULT_MAX_PHOTO_BYTES = 25 * 1024 * 1024;
const MAX_PHOTOS = 20;
const MAX_JSON_BODY_BYTES = 64 * 1024;
const AUTH_COOKIE_NAME = "vinted_ui_auth";

function inDockerDevcontainer(): boolean {
  return (
    fs.existsSync("/.dockerenv") &&
    fs.existsSync("/usr/local/etc/vscode-dev-containers")
  );
}

export function defaultStudioHost(): string {
  return inDockerDevcontainer() ? "0.0.0.0" : "127.0.0.1";
}

// ==============================================================================
// Supervised Internal Rust Bridge (`127.0.0.1:0`)
// ==============================================================================

export interface ManagedBridge {
  isOnline(): boolean;
  internalUrl(): string | undefined;
  restart(): Promise<void>;
  stop(): Promise<void>;
}

function hasConfiguredBridgeToken(repoRoot: string): boolean {
  if (process.env.VINTED_BRIDGE_TOKEN !== undefined) return true;
  const envFile = path.join(repoRoot, "vinted-draft/.env");
  if (!fs.existsSync(envFile)) return false;
  const text = fs.readFileSync(envFile, "utf8");
  return /^\s*(?:export\s+)?VINTED_BRIDGE_TOKEN\s*=/m.test(text);
}

// Supervises `vinted-draft bridge --addr 127.0.0.1:0` on an ephemeral internal
// loopback socket while `ui-server` exposes port 4720 externally. If neither
// `.env` nor `process.env` specifies `VINTED_BRIDGE_TOKEN`, a single in-memory
// 64-hex token is held for the lifetime of this supervisor so Violentmonkey
// remains paired across "Neuer Artikel" bridge restarts without touching `.env`.
export async function startManagedBridge(opts: {
  repoRoot: string;
  binaryPath: string;
  onLog?: (msg: string) => void;
}): Promise<ManagedBridge> {
  const outDir = path.join(opts.repoRoot, "tmp/vinted-dom");
  fs.mkdirSync(outDir, { recursive: true, mode: 0o700 });
  const vintedDraftDir = path.join(opts.repoRoot, "vinted-draft");

  const sessionEphemeralToken = hasConfiguredBridgeToken(opts.repoRoot)
    ? undefined
    : randomBytes(32).toString("hex");

  let child: ChildProcess | undefined;
  let currentUrl: string | undefined;
  let stopping = false;

  const stopChild = async (): Promise<void> => {
    const proc = child;
    child = undefined;
    currentUrl = undefined;
    if (!proc || proc.exitCode !== null) return;
    await new Promise<void>((resolve) => {
      const killTimer = setTimeout(() => {
        proc.kill("SIGKILL");
      }, 1500);
      proc.once("close", () => {
        clearTimeout(killTimer);
        resolve();
      });
      proc.kill("SIGTERM");
    });
  };

  const spawnChild = async (): Promise<void> => {
    await stopChild();
    if (stopping) return;
    const env: NodeJS.ProcessEnv = { ...process.env };
    if (sessionEphemeralToken) {
      env.VINTED_BRIDGE_TOKEN = sessionEphemeralToken;
    }

    await new Promise<void>((resolve, reject) => {
      const proc = spawn(
        opts.binaryPath,
        ["bridge", "--addr", "127.0.0.1:0", "--out-dir", outDir],
        {
          cwd: vintedDraftDir,
          env,
          stdio: ["ignore", "pipe", "pipe"],
        },
      );
      child = proc;

      let stderrBuf = "";
      let foundUrl: string | undefined;
      let tokenInstalled = false;
      let settled = false;

      const finish = (err?: Error) => {
        if (settled) return;
        settled = true;
        clearTimeout(startTimer);
        if (err) reject(err);
        else resolve();
      };

      const startTimer = setTimeout(() => {
        finish(new Error("Zeitlimit beim Starten der internen Rust-Bridge."));
      }, 10_000);

      proc.stderr.setEncoding("utf8").on("data", (chunk: string) => {
        stderrBuf += chunk;
        const lines = stderrBuf.split("\n");
        stderrBuf = lines.pop() ?? "";
        for (const line of lines) {
          const listenMatch =
            /bridge listening on (http:\/\/127\.0\.0\.1:\d+)/.exec(line);
          if (listenMatch?.[1]) {
            foundUrl = listenMatch[1];
          }
          if (line.includes("Schlüsseldatei:")) {
            tokenInstalled = true;
            opts.onLog?.(line.trim());
          }
          if (foundUrl && tokenInstalled) {
            currentUrl = foundUrl;
            finish();
          }
        }
      });

      proc.once("error", (err) => {
        finish(new Error(`Bridge-Start fehlgeschlagen: ${err.message}`));
      });

      proc.once("close", (code) => {
        if (child === proc) {
          currentUrl = undefined;
          child = undefined;
        }
        if (!settled) {
          finish(
            new Error(
              `Interne Rust-Bridge vorzeitig beendet (Exit ${code ?? 1}).`,
            ),
          );
        }
      });
    });
  };

  await spawnChild();

  return {
    isOnline: () => Boolean(child && child.exitCode === null && currentUrl),
    internalUrl: () => currentUrl,
    restart: async () => {
      await spawnChild();
    },
    stop: async () => {
      stopping = true;
      await stopChild();
    },
  };
}

// ==============================================================================
// Security Helpers & Request Parsing
// ==============================================================================

function constantTimeEquals(a: string, b: string): boolean {
  const bufA = Buffer.from(a, "utf8");
  const bufB = Buffer.from(b, "utf8");
  if (bufA.length !== bufB.length) return false;
  return timingSafeEqual(bufA, bufB);
}

function isAllowedHostHeader(hostHeader: string | undefined): boolean {
  if (!hostHeader) return false;
  const host = hostHeader.startsWith("[")
    ? hostHeader.slice(0, hostHeader.indexOf("]") + 1)
    : (hostHeader.split(":")[0] ?? "");
  return host === "127.0.0.1" || host === "localhost" || host === "[::1]";
}

function isSameLocalOrigin(
  originHeader: string | undefined,
  hostHeader: string | undefined,
): boolean {
  if (!originHeader) return true;
  try {
    const parsed = new URL(originHeader);
    return (
      parsed.protocol === "http:" &&
      isAllowedHostHeader(parsed.host) &&
      (!hostHeader || parsed.host === hostHeader)
    );
  } catch {
    return false;
  }
}

function parseCookies(cookieHeader: string | undefined): Map<string, string> {
  const out = new Map<string, string>();
  if (!cookieHeader) return out;
  for (const part of cookieHeader.split(";")) {
    const eq = part.indexOf("=");
    if (eq <= 0) continue;
    out.set(part.slice(0, eq).trim(), part.slice(eq + 1).trim());
  }
  return out;
}

function readBoundedBody(
  req: http.IncomingMessage,
  maxBytes: number,
): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    let total = 0;
    let rejected = false;
    req.on("data", (chunk: Buffer) => {
      if (rejected) return;
      total += chunk.length;
      if (total > maxBytes) {
        rejected = true;
        reject(Object.assign(new Error("Payload zu groß"), { status: 413 }));
        req.resume();
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      if (!rejected) resolve(Buffer.concat(chunks));
    });
    req.on("error", reject);
  });
}

function sendJson(
  res: http.ServerResponse,
  status: number,
  payload: unknown,
): void {
  const body = JSON.stringify(payload);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
  });
  res.end(body);
}

// ==============================================================================
// `pi-durable` Conversation Projection for Frontend SSE
// ==============================================================================

interface ProjectedMessage {
  id: string;
  role: "user" | "assistant";
  text: string;
}

interface ProjectedConversation {
  messages: ProjectedMessage[];
  partialText: string | null;
  live: {
    run: boolean;
    tools: Array<{ callId: string; name: string; status: string }>;
  };
}

function extractBlocksText(content: unknown): string {
  if (typeof content === "string") return content.trim();
  if (!Array.isArray(content)) return "";
  return content
    .filter((b): b is { type: "text"; text: string } =>
      Boolean(
        b &&
        typeof b === "object" &&
        b.type === "text" &&
        typeof b.text === "string",
      ),
    )
    .map((b) => b.text)
    .join("\n")
    .trim();
}

function projectConversation(view: ConversationView): ProjectedConversation {
  const messages: ProjectedMessage[] = [];
  for (const entry of view.entries) {
    if (UserEntry.is(entry)) {
      const text = (entry.model ?? [])
        .map((m) => extractBlocksText((m as { content?: unknown }).content))
        .filter(Boolean)
        .join("\n");
      if (text) messages.push({ id: String(entry.id), role: "user", text });
    } else if (AssistantEntry.is(entry)) {
      const text = (entry.model ?? [])
        .map((m) => extractBlocksText((m as { content?: unknown }).content))
        .filter(Boolean)
        .join("\n");
      if (text)
        messages.push({ id: String(entry.id), role: "assistant", text });
    }
  }

  const liveRaw = view.docs["pi.live"] as
    | {
        run?: unknown;
        generation?: { message?: { content?: unknown } };
        tools?: Array<{ callId: string; name: string; status: string }>;
      }
    | undefined;

  const partialText =
    extractBlocksText(liveRaw?.generation?.message?.content) || null;

  return {
    messages,
    partialText,
    live: {
      run: Boolean(liveRaw?.run),
      tools: (liveRaw?.tools ?? []).map((t) => ({
        callId: t.callId,
        name: t.name,
        status: t.status,
      })),
    },
  };
}

// ==============================================================================
// Single-Port Studio & Bridge Gateway Server
// ==============================================================================

interface StagedPhoto {
  id: string;
  name: string;
  sizeBytes: number;
  filePath: string;
  previewPath: string;
}

export interface StudioServerOptions {
  repoRoot: string;
  host?: string;
  port?: number;
  stagingRoot?: string;
  draftsDir?: string;
  binaryPath?: string;
  dbPath?: string;
  maxPhotoBytes?: number;
  bridge?: ManagedBridge;
  previewPhoto?: (filePath: string) => Promise<Buffer>;
  sessionDefaults?: Partial<
    Pick<
      VintedSessionOptions,
      "provider" | "modelId" | "thinking" | "models" | "runner"
    >
  >;
  onLog?: (msg: string) => void;
}

export interface RunningStudioServer {
  readonly port: number;
  readonly authToken: string;
  readonly launchUrl: string;
  close(): Promise<void>;
}

function isBridgeRoute(pathname: string): boolean {
  return (
    pathname === "/vinted-bridge.user.js" ||
    pathname === "/health" ||
    pathname === "/dom" ||
    pathname === "/commands" ||
    pathname.startsWith("/commands/") ||
    pathname.startsWith("/tabs/")
  );
}

const FORWARDED_BRIDGE_REQ_HEADERS = [
  "origin",
  "content-type",
  "x-vinted-bridge",
  "x-vinted-token",
  "x-vinted-tab",
  "x-vinted-launch",
  "x-vinted-run",
  "x-vinted-ttl-ms",
] as const;

const FORWARDED_BRIDGE_RES_HEADERS = [
  "content-type",
  "cache-control",
  "x-content-type-options",
  "cross-origin-resource-policy",
  "x-vinted-bridge-version",
] as const;

export async function startStudioServer(
  opts: StudioServerOptions,
): Promise<RunningStudioServer> {
  if (process.platform !== "win32") process.umask(0o077);

  const host = opts.host ?? defaultStudioHost();
  const port = opts.port ?? Number(process.env.VINTED_UI_PORT ?? DEFAULT_PORT);
  const binaryPath =
    opts.binaryPath ??
    path.join(opts.repoRoot, "vinted-draft/target/debug/vinted-draft");
  const stagingRoot =
    opts.stagingRoot ?? path.join(opts.repoRoot, "tmp/ui-staging");
  const maxPhotoBytes = opts.maxPhotoBytes ?? DEFAULT_MAX_PHOTO_BYTES;
  const authToken = randomBytes(32).toString("hex");

  const provider =
    opts.sessionDefaults?.provider ??
    process.env.VINTED_AGENT_PROVIDER ??
    "openai";
  const modelId =
    opts.sessionDefaults?.modelId ??
    process.env.VINTED_AGENT_MODEL ??
    "gpt-6.2-sol";
  const modelLabel = `${provider}/${modelId}`;

  const previewPhoto =
    opts.previewPhoto ??
    (async (filePath: string): Promise<Buffer> => {
      const { stdout } = await execFileAsync(
        binaryPath,
        ["preview", filePath],
        {
          env: {},
          encoding: "buffer",
          timeout: 45_000,
          maxBuffer: 9 * 1024 * 1024,
        },
      ).catch(() => {
        throw new Error(
          "Ungültiges Bildformat oder Größenlimit überschritten (erlaubt: JPEG, PNG, WebP bis 25 MiB / 50 MP).",
        );
      });
      return stdout;
    });

  fs.mkdirSync(stagingRoot, { recursive: true, mode: 0o700 });
  let stageDir = fs.mkdtempSync(path.join(stagingRoot, "stage-"));
  fs.chmodSync(stageDir, 0o700);

  let photos: StagedPhoto[] = [];
  let activeSession: VintedSession | undefined;
  let convWatch: WatchHandle<ConversationView> | undefined;
  let uiWatch: DocumentWatch<Readonly<DraftUiState>> | undefined;
  let latestUi: Readonly<DraftUiState> | null = null;
  let latestConv: ProjectedConversation | null = null;
  const sseClients = new Set<http.ServerResponse>();

  type TabConnectionState =
    "waiting" | "connected" | "auth_failed" | "inactive_test_tab" | "wrong_tab";

  let lastObservedTab: {
    state: TabConnectionState;
    label: string;
    detail: string;
    atMs: number;
  } = {
    state: "waiting",
    label: "KEIN TAB OFFEN",
    detail:
      "Bitte https://www.vinted.de/items/new in Firefox öffnen (mit aktivem Userscript).",
    atMs: 0,
  };

  const currentTabConnection = () => {
    if (
      lastObservedTab.state === "connected" &&
      Date.now() - lastObservedTab.atMs > 6_000
    ) {
      return {
        state: "waiting" as const,
        label: "KEIN TAB OFFEN",
        detail:
          "Seit >6s kein Signal vom Vinted-Tab. Bitte https://www.vinted.de/items/new in Firefox prüfen.",
      };
    }
    return {
      state: lastObservedTab.state,
      label: lastObservedTab.label,
      detail: lastObservedTab.detail,
    };
  };

  const ownsBridge = !opts.bridge;
  const bridge =
    opts.bridge ??
    (await startManagedBridge({
      repoRoot: opts.repoRoot,
      binaryPath,
      onLog: opts.onLog,
    }));

  const publicPhotos = () =>
    photos.map(({ id, name, sizeBytes }) => ({ id, name, sizeBytes }));

  const broadcastState = () => {
    if (sseClients.size === 0) return;
    const frame = `event: state\ndata: ${JSON.stringify({
      bridge: { online: bridge.isOnline() },
      tabConnection: currentTabConnection(),
      hasSession: Boolean(activeSession),
      photos: publicPhotos(),
      ui: latestUi,
      conversation: latestConv,
    })}\n\n`;
    for (const client of sseClients) {
      client.write(frame);
    }
  };

  const detachSessionWatches = async () => {
    const cw = convWatch;
    const uw = uiWatch;
    convWatch = undefined;
    uiWatch = undefined;
    await Promise.allSettled([cw?.stop(), uw?.stop()]);
  };

  const cleanupStageDir = () => {
    photos = [];
    if (fs.existsSync(stageDir)) {
      fs.rmSync(stageDir, { recursive: true, force: true });
    }
  };

  const resetStageDir = () => {
    cleanupStageDir();
    fs.mkdirSync(stagingRoot, { recursive: true, mode: 0o700 });
    stageDir = fs.mkdtempSync(path.join(stagingRoot, "stage-"));
    fs.chmodSync(stageDir, 0o700);
  };

  const attachSessionWatches = async (session: VintedSession) => {
    await detachSessionWatches();
    const cw = await session.watchConversation(BACKGROUND_CONTEXT);
    const uw = await session.watchUiState(BACKGROUND_CONTEXT);
    convWatch = cw;
    uiWatch = uw;
    latestConv = projectConversation(cw.value);
    latestUi = uw.value;
    broadcastState();

    cw.start(async (call) => {
      if (call.kind !== "value") return;
      latestConv = projectConversation(call.value);
      broadcastState();
    });
    uw.start(async (call) => {
      if (call.kind !== "value") return;
      latestUi = call.value;
      broadcastState();
    });
  };

  // Probe Firefox tab readiness without setting `VINTED_RUN_ID` so
  // `CommandQueue::accepts_run("")` leaves the run slot unbound for `VintedSession`.
  const probeVintedTab = async (): Promise<{
    state: "ready" | "occupied" | "not_ready" | "active_run" | "disconnected";
    label: string;
    detail: string;
  }> => {
    if (activeSession) {
      return {
        state: "active_run",
        label: "GEBUNDEN",
        detail: "Tab ist aktiv an den laufenden Entwurf gebunden.",
      };
    }
    const targetUrl = bridge.internalUrl();
    if (!targetUrl || !bridge.isOnline()) {
      return {
        state: "disconnected",
        label: "OFFLINE",
        detail: "Interne Rust-Bridge ist nicht erreichbar.",
      };
    }
    try {
      const probeRunner =
        opts.sessionDefaults?.runner ?? defaultRunner(binaryPath);
      const res = await probeRunner(
        ["bridge-exec", "--url", targetUrl, "--timeout-secs", "4", "inspect"],
        path.join(opts.repoRoot, "vinted-draft"),
      );
      const parsed = JSON.parse(formatRunOutput(res));
      assertProtocol(parsed);
      try {
        assertReadyEmptyForm(parsed.snapshot);
        return {
          state: "ready",
          label: "BEREIT",
          detail: "Gekoppeltes Vinted-Formular ist leer und bereit.",
        };
      } catch (formErr) {
        const msg =
          formErr instanceof Error ? formErr.message : String(formErr);
        const occupied = msg.includes("nicht leer");
        return {
          state: occupied ? "occupied" : "not_ready",
          label: occupied ? "NICHT LEER" : "NICHT BEREIT",
          detail: msg,
        };
      }
    } catch (err) {
      return {
        state: "disconnected",
        label: "KEIN TAB",
        detail:
          err instanceof Error
            ? err.message
            : "Kein gekoppelter Vinted-Tab auf https://www.vinted.de/items/new erreichbar.",
      };
    }
  };

  const proxyBridgeRequest = async (
    req: http.IncomingMessage,
    res: http.ServerResponse,
  ): Promise<void> => {
    const internal = bridge.internalUrl();
    if (!internal || !bridge.isOnline()) {
      sendJson(res, 503, { error: "bridge_unavailable" });
      return;
    }

    let body: Buffer;
    try {
      body = await readBoundedBody(req, MAX_BRIDGE_PROXY_BYTES);
    } catch {
      sendJson(res, 413, { error: "payload_too_large" });
      return;
    }

    const upstreamUrl = new URL(req.url ?? "/", internal);
    const outHeaders: Record<string, string> = {
      connection: "close",
    };
    for (const key of FORWARDED_BRIDGE_REQ_HEADERS) {
      const val = req.headers[key];
      if (typeof val === "string") outHeaders[key] = val;
    }
    if (body.length > 0 || req.method === "POST" || req.method === "PUT") {
      outHeaders["content-length"] = String(body.length);
    }

    await new Promise<void>((resolve) => {
      const proxyReq = http.request(
        {
          hostname: upstreamUrl.hostname,
          port: Number(upstreamUrl.port),
          method: req.method,
          path: upstreamUrl.pathname + upstreamUrl.search,
          headers: outHeaders,
          agent: false,
        },
        (proxyRes) => {
          const status = proxyRes.statusCode ?? 502;
          if (upstreamUrl.pathname === "/commands/next") {
            const prevState = lastObservedTab.state;
            const hasLaunch = Boolean(req.headers["x-vinted-launch"]);
            if (status === 200 || status === 204) {
              lastObservedTab = {
                state: "connected",
                label: "VERBUNDEN",
                detail:
                  "Firefox-Tab auf vinted.de/items/new ist gekoppelt und aktiv.",
                atMs: Date.now(),
              };
            } else if (status === 403) {
              lastObservedTab = {
                state: "auth_failed",
                label: "SCHLÜSSEL PRÜFEN (403)",
                detail:
                  "Firefox-Tab sendet einen ungültigen Schlüssel (HTTP 403). Bitte im Violentmonkey-Menü „Entwurfs-Bridge koppeln“ mit ~/.local/state/auto-vinted/bridge.token ausführen.",
                atMs: Date.now(),
              };
            } else if (status === 409 && hasLaunch) {
              lastObservedTab = {
                state: "inactive_test_tab",
                label: "ALTER TEST-TAB (409)",
                detail:
                  "Der offene Vinted-Tab ist ein abgeschlossener #auto-vinted-Testtab (HTTP 409). Bitte schließen und https://www.vinted.de/items/new normal öffnen.",
                atMs: Date.now(),
              };
            } else if (status === 409) {
              lastObservedTab = {
                state: "wrong_tab",
                label: "ANDERER TAB GEBUNDEN (409)",
                detail:
                  "Ein anderer Vinted-Tab war zuerst verbunden (HTTP 409). Alten Vinted-Tab schließen, neues items/new öffnen und „⟳ Neuer Artikel“ klicken.",
                atMs: Date.now(),
              };
            }
            if (lastObservedTab.state !== prevState) {
              if (status === 403 || status === 409) {
                opts.onLog?.(`⚠️ ${lastObservedTab.detail}`);
              }
              broadcastState();
            }
          }

          const responseHeaders: Record<string, string> = {};
          for (const h of FORWARDED_BRIDGE_RES_HEADERS) {
            const val = proxyRes.headers[h];
            if (typeof val === "string") responseHeaders[h] = val;
          }
          res.writeHead(status, responseHeaders);
          proxyRes.pipe(res);
          proxyRes.once("end", resolve);
        },
      );
      proxyReq.once("error", () => {
        if (!res.headersSent) {
          sendJson(res, 502, { error: "bridge_proxy_error" });
        } else {
          res.end();
        }
        resolve();
      });
      if (body.length > 0) proxyReq.write(body);
      proxyReq.end();
    });
  };

  const server = http.createServer(async (req, res) => {
    try {
      // Every OPTIONS request (CORS preflight) is rejected immediately with zero
      // Access-Control-Allow-* headers, matching the Rust bridge SOP model.
      if (req.method === "OPTIONS") {
        sendJson(res, 403, { error: "forbidden" });
        return;
      }

      const parsedUrl = new URL(req.url ?? "/", "http://127.0.0.1");
      const pathname = parsedUrl.pathname;

      // 1. Transparently forward Violentmonkey / CLI bridge routes.
      if (isBridgeRoute(pathname)) {
        await proxyBridgeRequest(req, res);
        return;
      }

      // 2. Enforce DNS-rebinding Host header guard on all Studio UI routes.
      if (!isAllowedHostHeader(req.headers.host)) {
        sendJson(res, 403, { error: "ungueltiger_host" });
        return;
      }

      // 3. Exchange startup `?auth=<token>` query parameter for an HttpOnly cookie.
      const queryToken = parsedUrl.searchParams.get("auth");
      if (pathname === "/" && req.method === "GET" && queryToken !== null) {
        if (!constantTimeEquals(queryToken, authToken)) {
          sendJson(res, 403, {
            error:
              "Ungültiger Zugangslink. Bitte aktuelle Start-URL aus dem Terminal öffnen.",
          });
          return;
        }
        res.writeHead(303, {
          Location: "/",
          "Cache-Control": "no-store",
          "Set-Cookie": `${AUTH_COOKIE_NAME}=${authToken}; HttpOnly; SameSite=Strict; Path=/`,
        });
        res.end();
        return;
      }

      // 4. Require valid session cookie on every Studio route.
      const cookies = parseCookies(req.headers.cookie);
      const cookieVal = cookies.get(AUTH_COOKIE_NAME) ?? "";
      if (!constantTimeEquals(cookieVal, authToken)) {
        sendJson(res, 403, {
          error:
            "Nicht angemeldet. Bitte Start-URL mit ?auth=… aus dem Terminal öffnen.",
        });
        return;
      }

      // 5. Require CSRF header + local Origin on all mutating endpoints.
      const isReadMethod = req.method === "GET" || req.method === "HEAD";
      if (!isReadMethod) {
        const fetchSite = req.headers["sec-fetch-site"];
        if (
          req.headers["x-vinted-ui"] !== "1" ||
          !isSameLocalOrigin(req.headers.origin, req.headers.host) ||
          (typeof fetchSite === "string" &&
            fetchSite !== "same-origin" &&
            fetchSite !== "none")
        ) {
          sendJson(res, 403, { error: "csrf_rejected" });
          return;
        }
      }

      // --- Studio UI HTML ---
      if (req.method === "GET" && pathname === "/") {
        const nonce = randomBytes(16).toString("base64");
        const html = renderStudioHtml({ nonce, modelLabel });
        res.writeHead(200, {
          "Content-Type": "text/html; charset=utf-8",
          "Cache-Control": "no-store",
          "X-Content-Type-Options": "nosniff",
          "X-Frame-Options": "DENY",
          "Referrer-Policy": "no-referrer",
          "Content-Security-Policy": [
            "default-src 'none'",
            `script-src 'nonce-${nonce}'`,
            `style-src 'nonce-${nonce}'`,
            "img-src 'self' blob: data:",
            "connect-src 'self'",
            "base-uri 'none'",
            "form-action 'self'",
            "frame-ancestors 'none'",
          ].join("; "),
        });
        res.end(html);
        return;
      }

      // --- Status & Optional Live Tab Probe ---
      if (req.method === "GET" && pathname === "/api/status") {
        const tab =
          parsedUrl.searchParams.get("probe") === "1"
            ? await probeVintedTab()
            : undefined;
        sendJson(res, 200, {
          bridge: { online: bridge.isOnline() },
          tabConnection: currentTabConnection(),
          hasSession: Boolean(activeSession),
          photos: publicPhotos(),
          ui: latestUi,
          tab,
        });
        return;
      }

      // --- SSE Stream (`pi-durable` live state + reload rehydration) ---
      if (req.method === "GET" && pathname === "/api/runs/events") {
        res.writeHead(200, {
          "Content-Type": "text/event-stream; charset=utf-8",
          "Cache-Control": "no-cache, no-store",
          Connection: "keep-alive",
          "X-Content-Type-Options": "nosniff",
        });
        sseClients.add(res);
        res.write(
          `event: state\ndata: ${JSON.stringify({
            bridge: { online: bridge.isOnline() },
            tabConnection: currentTabConnection(),
            hasSession: Boolean(activeSession),
            photos: publicPhotos(),
            ui: latestUi,
            conversation: latestConv,
          })}\n\n`,
        );
        const keepAlive = setInterval(() => {
          res.write(": ping\n\n");
        }, 15_000);
        req.once("close", () => {
          clearInterval(keepAlive);
          sseClients.delete(res);
        });
        return;
      }

      // --- Upload Photo ---
      if (req.method === "POST" && pathname === "/api/photos") {
        if (activeSession) {
          sendJson(res, 409, {
            error:
              "Während eines aktiven Entwurfs können keine neuen Fotos hinzugefügt werden.",
          });
          return;
        }
        if (photos.length >= MAX_PHOTOS) {
          sendJson(res, 400, { error: "Maximal 20 Fotos erlaubt." });
          return;
        }
        let bytes: Buffer;
        try {
          bytes = await readBoundedBody(req, maxPhotoBytes);
        } catch {
          sendJson(res, 413, {
            error: "Foto überschreitet das Größenlimit.",
          });
          return;
        }
        if (bytes.length === 0) {
          sendJson(res, 400, { error: "Leere Bilddatei." });
          return;
        }

        const rawHeaderName = String(
          req.headers["x-photo-name"] ?? "photo.jpg",
        );
        let decodedName = "photo.jpg";
        try {
          decodedName =
            path.basename(decodeURIComponent(rawHeaderName)).slice(0, 120) ||
            "photo.jpg";
        } catch {
          decodedName = "photo.jpg";
        }

        const id = randomUUID().slice(0, 12);
        const filePath = path.join(stageDir, `photo-${id}.img`);
        const previewPath = path.join(stageDir, `photo-${id}.preview.jpg`);
        fs.writeFileSync(filePath, bytes, { mode: 0o600, flag: "wx" });

        try {
          const previewBytes = await previewPhoto(filePath);
          fs.writeFileSync(previewPath, previewBytes, {
            mode: 0o600,
            flag: "wx",
          });
        } catch (err) {
          fs.rmSync(filePath, { force: true });
          fs.rmSync(previewPath, { force: true });
          sendJson(res, 422, {
            error: err instanceof Error ? err.message : "Foto ungültig.",
          });
          return;
        }

        photos.push({
          id,
          name: decodedName,
          sizeBytes: bytes.length,
          filePath,
          previewPath,
        });
        broadcastState();
        sendJson(res, 200, { photos: publicPhotos() });
        return;
      }

      // --- Reorder Photos ---
      if (req.method === "PUT" && pathname === "/api/photos/order") {
        if (activeSession) {
          sendJson(res, 409, { error: "Entwurf läuft bereits." });
          return;
        }
        const body = JSON.parse(
          (await readBoundedBody(req, MAX_JSON_BODY_BYTES)).toString("utf8"),
        ) as { ids?: unknown };
        if (
          !Array.isArray(body.ids) ||
          body.ids.length !== photos.length ||
          new Set(body.ids).size !== photos.length
        ) {
          sendJson(res, 400, { error: "Ungültige Fotoreihenfolge." });
          return;
        }
        const byId = new Map(photos.map((p) => [p.id, p]));
        const nextOrder: StagedPhoto[] = [];
        for (const id of body.ids) {
          const found = typeof id === "string" ? byId.get(id) : undefined;
          if (!found) {
            sendJson(res, 400, { error: "Unbekannte Foto-ID." });
            return;
          }
          nextOrder.push(found);
        }
        photos = nextOrder;
        broadcastState();
        sendJson(res, 200, { photos: publicPhotos() });
        return;
      }

      // --- Delete Photo / Serve Preview ---
      const photoMatch =
        /^\/api\/photos\/([a-zA-Z0-9_-]+)(?:\/(preview))?$/.exec(pathname);
      if (photoMatch) {
        const photoId = photoMatch[1]!;
        const isPreview = photoMatch[2] === "preview";
        const entry = photos.find((p) => p.id === photoId);
        if (!entry) {
          sendJson(res, 404, { error: "Foto nicht gefunden." });
          return;
        }
        if (isPreview && req.method === "GET") {
          const bytes = fs.readFileSync(entry.previewPath);
          res.writeHead(200, {
            "Content-Type": "image/jpeg",
            "Cache-Control": "private, no-store",
            "X-Content-Type-Options": "nosniff",
          });
          res.end(bytes);
          return;
        }
        if (!isPreview && req.method === "DELETE") {
          if (activeSession) {
            sendJson(res, 409, { error: "Entwurf läuft bereits." });
            return;
          }
          photos = photos.filter((p) => p.id !== photoId);
          fs.rmSync(entry.filePath, { force: true });
          fs.rmSync(entry.previewPath, { force: true });
          broadcastState();
          sendJson(res, 200, { photos: publicPhotos() });
          return;
        }
      }

      // --- Start `pi-durable` Run ---
      if (req.method === "POST" && pathname === "/api/runs/start") {
        if (activeSession) {
          sendJson(res, 409, { error: "Es läuft bereits eine Sitzung." });
          return;
        }
        if (photos.length === 0) {
          sendJson(res, 400, {
            error: "Bitte zuerst mindestens ein Foto hinzufügen.",
          });
          return;
        }
        const internalUrl = bridge.internalUrl();
        if (!internalUrl || !bridge.isOnline()) {
          sendJson(res, 503, {
            error: "Interne Rust-Bridge ist nicht online.",
          });
          return;
        }

        const body = JSON.parse(
          (await readBoundedBody(req, MAX_JSON_BODY_BYTES)).toString("utf8") ||
            "{}",
        ) as { price?: unknown; notes?: unknown };
        const price =
          typeof body.price === "string" && body.price.trim()
            ? body.price.trim()
            : undefined;
        const notes =
          typeof body.notes === "string" && body.notes.trim()
            ? body.notes.trim()
            : undefined;

        let session: VintedSession;
        try {
          session = await VintedSession.open({
            repoRoot: opts.repoRoot,
            photos: photos.map((p) => p.filePath),
            price,
            notes,
            bridgeUrl: internalUrl,
            draftsDir: opts.draftsDir,
            workDir: opts.draftsDir,
            binaryPath,
            dbPath: opts.dbPath,
            ...opts.sessionDefaults,
            onLog: opts.onLog,
          });
        } catch (openErr) {
          const rawMsg =
            openErr instanceof Error ? openErr.message : String(openErr);
          const tabConn = currentTabConnection();
          if (
            rawMsg.includes("Formular und Verbindung prüfen") &&
            tabConn.state !== "connected"
          ) {
            throw new Error(tabConn.detail);
          }
          throw openErr;
        }

        activeSession = session;
        await attachSessionWatches(session);
        // Kick off the initial turn in the background; live progress arrives via SSE.
        void session.runInitialTurn().catch((err) => {
          opts.onLog?.(
            `Fehler im Agentenlauf: ${err instanceof Error ? err.message : String(err)}`,
          );
        });
        sendJson(res, 200, { ok: true });
        return;
      }

      // --- Follow-up Input ---
      if (req.method === "POST" && pathname === "/api/runs/input") {
        if (!activeSession) {
          sendJson(res, 409, { error: "Keine aktive Sitzung." });
          return;
        }
        const body = JSON.parse(
          (await readBoundedBody(req, MAX_JSON_BODY_BYTES)).toString("utf8") ||
            "{}",
        ) as { text?: unknown };
        const text = typeof body.text === "string" ? body.text.trim() : "";
        if (!text) {
          sendJson(res, 400, { error: "Nachricht darf nicht leer sein." });
          return;
        }
        void activeSession.submitFollowUp(text).catch((err) => {
          opts.onLog?.(
            `Fehler bei Rückfrage: ${err instanceof Error ? err.message : String(err)}`,
          );
        });
        sendJson(res, 200, { ok: true });
        return;
      }

      // --- Abort Active Generation ---
      if (req.method === "POST" && pathname === "/api/runs/abort") {
        if (activeSession) {
          await activeSession.abort();
        }
        sendJson(res, 200, { ok: true });
        return;
      }

      // --- Serve Verified Measurement Overlay PNG ---
      if (req.method === "GET" && pathname === "/api/runs/overlay") {
        const overlay = activeSession?.overlayPath();
        if (!overlay || !fs.existsSync(overlay)) {
          sendJson(res, 404, { error: "Kein Kontrollbild vorhanden." });
          return;
        }
        const png = fs.readFileSync(overlay);
        res.writeHead(200, {
          "Content-Type": "image/png",
          "Cache-Control": "private, no-store",
          "X-Content-Type-Options": "nosniff",
        });
        res.end(png);
        return;
      }

      // --- Reset Session & Restart Internal Bridge for Next Garment ---
      if (req.method === "POST" && pathname === "/api/reset") {
        await detachSessionWatches();
        if (activeSession) {
          await activeSession.close();
          activeSession = undefined;
        }
        latestUi = null;
        latestConv = null;
        resetStageDir();
        await bridge.restart();
        lastObservedTab = {
          state: "waiting",
          label: "KEIN TAB OFFEN",
          detail:
            "Bridge neu gestartet – warte auf https://www.vinted.de/items/new in Firefox.",
          atMs: 0,
        };
        broadcastState();
        sendJson(res, 200, {
          ok: true,
          bridge: { online: bridge.isOnline() },
          photos: [],
        });
        return;
      }

      sendJson(res, 404, { error: "not_found" });
    } catch (err) {
      const status =
        typeof (err as { status?: unknown })?.status === "number"
          ? (err as { status: number }).status
          : 500;
      const msg = err instanceof Error ? err.message : "Interner Serverfehler";
      if (!res.headersSent) {
        sendJson(res, status >= 400 && status < 600 ? status : 400, {
          error: msg,
        });
      } else {
        res.end();
      }
    }
  });

  try {
    await new Promise<void>((resolve, reject) => {
      server.once("error", (err: NodeJS.ErrnoException) => {
        if (err.code === "EADDRINUSE") {
          reject(
            new Error(
              `Port ${port} ist bereits belegt (läuft noch ./scripts/start-bridge.sh in einem anderen Tab? Bitte dort mit Ctrl+C beenden – start-ui.sh verwaltet die Bridge automatisch mit).`,
            ),
          );
        } else {
          reject(err);
        }
      });
      server.listen(port, host, resolve);
    });
  } catch (err) {
    cleanupStageDir();
    if (ownsBridge) await bridge.stop();
    throw err;
  }

  const addr = server.address();
  const boundPort = addr && typeof addr !== "string" ? addr.port : DEFAULT_PORT;
  const launchUrl = `http://127.0.0.1:${boundPort}/?auth=${authToken}`;

  return {
    port: boundPort,
    authToken,
    launchUrl,
    close: async () => {
      for (const client of sseClients) {
        client.end();
      }
      sseClients.clear();
      await detachSessionWatches();
      if (activeSession) {
        await activeSession.close();
        activeSession = undefined;
      }
      cleanupStageDir();
      await new Promise<void>((resolve) => server.close(() => resolve()));
      if (ownsBridge) {
        await bridge.stop();
      }
    },
  };
}

// ==============================================================================
// CLI Entrypoint (`./scripts/start-ui.sh` / `npm --prefix vinted-agent run ui`)
// ==============================================================================

function parseUiCliArgs(argv: string[]): {
  port?: number;
  host?: string;
  dbPath?: string;
} {
  const out: { port?: number; host?: string; dbPath?: string } = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const next = () => {
      const val = argv[++i];
      if (!val || val.startsWith("-")) {
        throw new Error(`Wert fehlt für ${arg}`);
      }
      return val;
    };
    if (arg === "--port") {
      const p = Number(next());
      if (!Number.isInteger(p) || p < 0 || p > 65535) {
        throw new Error("Ungültiger Port");
      }
      out.port = p;
    } else if (arg === "--host") {
      const h = next();
      if (h !== "127.0.0.1" && h !== "0.0.0.0" && h !== "::1") {
        throw new Error("Nur lokale Loopback-Listener erlaubt.");
      }
      out.host = h;
    } else if (arg === "--db") {
      out.dbPath = path.resolve(next());
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        "Usage: ./scripts/start-ui.sh [--port 4720] [--host 127.0.0.1] [--db tmp/ui.sqlite]",
      );
      process.exit(0);
    } else {
      throw new Error(`Unbekanntes Argument: ${arg}`);
    }
  }
  return out;
}

async function runCli(): Promise<void> {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const repoRoot = path.resolve(here, "..", "..");
  const cliOpts = parseUiCliArgs(process.argv.slice(2));

  const running = await startStudioServer({
    repoRoot,
    port: cliOpts.port,
    host: cliOpts.host,
    dbPath: cliOpts.dbPath,
    onLog: (msg) => console.error(msg),
  });

  console.log("\n============================================================");
  console.log(
    "  AUTO-VINTED // STUDIO + BRIDGE (Single-Port :" + running.port + ")",
  );
  console.log("============================================================");
  console.log("  Studio im Browser öffnen:");
  console.log(`  ${running.launchUrl}\n`);
  console.log(
    `  Userscript-URL (einmalig): http://127.0.0.1:${running.port}/vinted-bridge.user.js`,
  );
  console.log("  Beenden mit Ctrl+C.");
  console.log("============================================================\n");

  let shuttingDown = false;
  const shutdown = async () => {
    if (shuttingDown) return;
    shuttingDown = true;
    console.error("\nFahre Studio & interne Rust-Bridge herunter…");
    await running.close();
    process.exit(0);
  };

  process.once("SIGINT", () => void shutdown());
  process.once("SIGTERM", () => void shutdown());
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  runCli().catch((err) => {
    console.error(err instanceof Error ? err.message : err);
    process.exit(1);
  });
}
