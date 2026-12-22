import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { createModels } from "@earendil-works/pi-ai/models";
import {
  fauxAssistantMessage,
  fauxProvider,
  fauxText,
  fauxThinking,
  fauxToolCall,
} from "@earendil-works/pi-ai/providers/faux";
import type { VintedCliRunner } from "./vinted-extension.js";
import {
  type ManagedBridge,
  startManagedBridge,
  startStudioServer,
} from "./ui-server.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const candidateRoot = path.resolve(here, "..", "..");
const repoRoot = fs.existsSync(path.join(candidateRoot, "vinted-draft"))
  ? candidateRoot
  : process.cwd();

function makeTestTempDir(prefix: string): string {
  const base = path.join(repoRoot, "tmp");
  fs.mkdirSync(base, { recursive: true, mode: 0o700 });
  return fs.mkdtempSync(path.join(base, prefix));
}

// Start a lightweight fake internal bridge on 127.0.0.1:0 so we can verify
// Single-Port proxy forwarding (headers, status codes, 204 empty responses,
// and restarts) without touching port 4720.
async function startFakeInternalBridge(): Promise<{
  bridge: ManagedBridge;
  requests: Array<{
    method: string;
    url: string;
    headers: http.IncomingHttpHeaders;
    body: string;
  }>;
  restarts: () => number;
  close: () => Promise<void>;
}> {
  const requests: Array<{
    method: string;
    url: string;
    headers: http.IncomingHttpHeaders;
    body: string;
  }> = [];
  let restartCount = 0;

  const srv = http.createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (c: Buffer) => chunks.push(c));
    req.on("end", () => {
      const body = Buffer.concat(chunks).toString("utf8");
      requests.push({
        method: req.method ?? "GET",
        url: req.url ?? "/",
        headers: req.headers,
        body,
      });
      if (req.url === "/vinted-bridge.user.js") {
        res.writeHead(200, {
          "Content-Type": "text/javascript; charset=utf-8",
        });
        res.end("// ==UserScript==\n");
        return;
      }
      if (req.url === "/health") {
        if (req.headers["x-vinted-token"] !== "secret64") {
          res.writeHead(403, { "Content-Type": "application/json" });
          res.end(JSON.stringify({ error: "forbidden" }));
          return;
        }
        res.writeHead(200, {
          "Content-Type": "application/json",
          "X-Vinted-Bridge-Version": "1.2.2",
        });
        res.end(JSON.stringify({ ok: true }));
        return;
      }
      if (req.url === "/commands/next") {
        if (req.headers["x-vinted-token"] !== "secret64") {
          res.writeHead(403, { "Content-Type": "application/json" });
          res.end(JSON.stringify({ error: "forbidden" }));
          return;
        }
        if (req.headers["x-vinted-tab"] === "wrong-tab") {
          res.writeHead(409, { "Content-Type": "application/json" });
          res.end(JSON.stringify({ error: "wrong_tab" }));
          return;
        }
        res.writeHead(204, { "X-Vinted-Bridge-Version": "1.2.2" });
        res.end();
        return;
      }
      res.writeHead(202, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ id: 1, status: "queued" }));
    });
  });

  await new Promise<void>((resolve) => srv.listen(0, "127.0.0.1", resolve));
  const addr = srv.address();
  if (!addr || typeof addr === "string") throw new Error("No address");
  const internalUrl = `http://127.0.0.1:${addr.port}`;

  return {
    requests,
    restarts: () => restartCount,
    bridge: {
      isOnline: () => true,
      internalUrl: () => internalUrl,
      restart: async () => {
        restartCount++;
      },
      stop: async () => {},
    },
    close: () =>
      new Promise<void>((resolve) => {
        srv.close(() => resolve());
      }),
  };
}

function rawRequest(opts: {
  port: number;
  method?: string;
  path: string;
  headers?: Record<string, string>;
  body?: Buffer | string;
}): Promise<{
  status: number;
  headers: http.IncomingHttpHeaders;
  body: Buffer;
}> {
  return new Promise((resolve, reject) => {
    const req = http.request(
      {
        host: "127.0.0.1",
        port: opts.port,
        method: opts.method ?? "GET",
        path: opts.path,
        headers: opts.headers,
      },
      (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () =>
          resolve({
            status: res.statusCode ?? 0,
            headers: res.headers,
            body: Buffer.concat(chunks),
          }),
        );
      },
    );
    req.on("error", reject);
    if (opts.body) req.write(opts.body);
    req.end();
  });
}

test("Single-Port server enforces cookie/Host/Origin/CSRF guards while transparently proxying bridge routes", async (t) => {
  const sandbox = makeTestTempDir("ui-sec-test-");
  const fakeBridge = await startFakeInternalBridge();
  const studio = await startStudioServer({
    repoRoot,
    host: "127.0.0.1",
    port: 0,
    stagingRoot: path.join(sandbox, "staging"),
    bridge: fakeBridge.bridge,
    previewPhoto: async (file) => fs.readFileSync(file),
  });
  t.after(async () => {
    await studio.close();
    await fakeBridge.close();
    fs.rmSync(sandbox, { recursive: true, force: true });
  });

  // 1. Bridge routes work WITHOUT Studio UI cookie and preserve Violentmonkey headers/status.
  const us = await rawRequest({
    port: studio.port,
    path: "/vinted-bridge.user.js",
  });
  assert.equal(us.status, 200);
  assert.match(us.body.toString("utf8"), /UserScript/);

  const badHealth = await rawRequest({
    port: studio.port,
    path: "/health",
  });
  assert.equal(badHealth.status, 403);

  const okHealth = await rawRequest({
    port: studio.port,
    path: "/health",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": "secret64",
      Origin: "https://www.vinted.de",
    },
  });
  assert.equal(okHealth.status, 200);
  assert.equal(okHealth.headers["x-vinted-bridge-version"], "1.2.2");

  const pollNext = await rawRequest({
    port: studio.port,
    path: "/commands/next",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": "secret64",
      "X-Vinted-Tab": "tab-1",
      "X-Vinted-Launch": "ticket-99",
    },
  });
  assert.equal(pollNext.status, 204);
  assert.equal(fakeBridge.requests.at(-1)?.headers["x-vinted-tab"], "tab-1");
  assert.equal(
    fakeBridge.requests.at(-1)?.headers["x-vinted-launch"],
    "ticket-99",
  );

  const tabsNext = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/tabs/next",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": "opener-token",
    },
  });
  assert.equal(tabsNext.status, 202);
  assert.equal(fakeBridge.requests.at(-1)?.url, "/tabs/next");

  // 2. CORS preflight OPTIONS is strictly rejected with 403 and zero CORS headers.
  const preflight = await rawRequest({
    port: studio.port,
    method: "OPTIONS",
    path: "/api/photos",
    headers: { Origin: "https://evil.example" },
  });
  assert.equal(preflight.status, 403);
  assert.equal(preflight.headers["access-control-allow-origin"], undefined);

  // 3. Unauthenticated UI and API access is rejected with 403.
  const unauthRoot = await rawRequest({ port: studio.port, path: "/" });
  assert.equal(unauthRoot.status, 403);
  const unauthApi = await rawRequest({
    port: studio.port,
    path: "/api/status",
  });
  assert.equal(unauthApi.status, 403);
  const badAuth = await rawRequest({
    port: studio.port,
    path: "/?auth=wrongtoken",
  });
  assert.equal(badAuth.status, 403);

  // 4. Valid startup token exchanges for HttpOnly; SameSite=Strict cookie + 303 redirect.
  const login = await rawRequest({
    port: studio.port,
    path: `/?auth=${studio.authToken}`,
  });
  assert.equal(login.status, 303);
  assert.equal(login.headers.location, "/");
  const setCookie = login.headers["set-cookie"]?.[0] ?? "";
  assert.match(setCookie, /HttpOnly/);
  assert.match(setCookie, /SameSite=Strict/);
  const cookie = setCookie.split(";")[0]!;

  // 5. Foreign Host header (DNS-rebinding attempt) is rejected even with cookie.
  const badHost = await rawRequest({
    port: studio.port,
    path: "/api/status",
    headers: { Cookie: cookie, Host: `evil.rebind.test:${studio.port}` },
  });
  assert.equal(badHost.status, 403);

  // 6. Mutations without X-Vinted-UI: 1 or with foreign Origin are rejected.
  const noCsrfHeader = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/reset",
    headers: { Cookie: cookie },
  });
  assert.equal(noCsrfHeader.status, 403);

  const crossOriginPost = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/reset",
    headers: {
      Cookie: cookie,
      "X-Vinted-UI": "1",
      Origin: "https://www.vinted.de",
    },
  });
  assert.equal(crossOriginPost.status, 403);

  // 7. Authenticated GET / renders slim Studio HTML with Quick Guide, inline usage/overlay in console, no rigid field matrix, and CSP header.
  const page = await rawRequest({
    port: studio.port,
    path: "/",
    headers: { Cookie: cookie },
  });
  assert.equal(page.status, 200);
  assert.match(
    String(page.headers["content-security-policy"]),
    /script-src 'nonce-/,
  );
  const html = page.body.toString("utf8");
  assert.match(html, /KURZANLEITUNG/);
  assert.doesNotMatch(html, /FORMULAR-INSPEKTOR/);
  assert.doesNotMatch(html, /id="fieldMatrix"/);
  assert.match(html, /id="usagePill"/);
  assert.match(html, /id="overlayContainer"/);
  assert.match(html, /id="openPopupBtn"/);
  assert.match(html, /waitForPopupConnection/);
  assert.match(html, /FERTIG \/\/ AUTO-VINTED/);
  assert.doesNotMatch(html, /renderInspector/);

  // 8. Passive Violentmonkey telemetry reports live Firefox tab connection state (204, 403, 409).
  const statusConnected = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        path: "/api/status",
        headers: { Cookie: cookie },
      })
    ).body.toString("utf8"),
  );
  assert.equal(statusConnected.tabConnection.state, "connected");

  await rawRequest({
    port: studio.port,
    path: "/commands/next",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": "wrong-token",
      "X-Vinted-Tab": "tab-1",
    },
  });
  const status403 = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        path: "/api/status",
        headers: { Cookie: cookie },
      })
    ).body.toString("utf8"),
  );
  assert.equal(status403.tabConnection.state, "auth_failed");

  await rawRequest({
    port: studio.port,
    path: "/commands/next",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": "secret64",
      "X-Vinted-Tab": "wrong-tab",
      "X-Vinted-Launch": "old-ticket",
    },
  });
  const status409 = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        path: "/api/status",
        headers: { Cookie: cookie },
      })
    ).body.toString("utf8"),
  );
  assert.equal(status409.tabConnection.state, "inactive_test_tab");
});

test("Studio upload, reorder, pi-durable SSE stream, F5 reload rehydration, overlay, and reset cleanup", async (t) => {
  const sandbox = makeTestTempDir("ui-flow-test-");
  const previousHome = process.env.HOME;
  process.env.HOME = sandbox;
  const fakeBridge = await startFakeInternalBridge();

  const tokenDir = path.join(sandbox, ".local/state/auto-vinted");
  fs.mkdirSync(tokenDir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(tokenDir, "bridge.token"), "b".repeat(64), {
    mode: 0o600,
  });

  const draftsDir = path.join(sandbox, "drafts");
  fs.mkdirSync(draftsDir, { recursive: true, mode: 0o700 });
  const draftDir = path.join(draftsDir, "draft-ui01");
  const stagingRoot = path.join(sandbox, "staging");

  let createdFiles: string[] = [];
  let formReady = false;
  const runner: VintedCliRunner = async (args) => {
    const sub = args[1] === "--url" ? [args[0], ...args.slice(3)] : [...args];
    if (sub[0] === "bridge-exec" && sub[1] === "inspect") {
      if (!formReady) {
        return {
          exitCode: 0,
          stderr: "",
          stdout: JSON.stringify({
            detail: "DOM ausgelesen (draft-v2)",
            snapshot: {
              url: "https://www.vinted.de/items/new",
              fields: [],
              buttons: [],
              open_options: [],
              overlays: [],
            },
            open_fields: [],
          }),
        };
      }
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          detail: "DOM ausgelesen (draft-v2)",
          snapshot: {
            url: "https://www.vinted.de/items/new",
            fields: [
              { data_testid: "title--input", value: "Wollpullover Grau" },
              { data_testid: "description--input", value: "Weicher Pullover" },
              { data_testid: "price-input--input", value: "25,00" },
            ],
            buttons: [
              {
                data_testid: "media-select-grid-delete-button-0",
                photo_ref: "r1",
              },
              {
                data_testid: "media-select-grid-delete-button-1",
                photo_ref: "r2",
              },
              { data_testid: "small-package-size--cell", checked: true },
            ],
            open_options: [],
            overlays: [],
          },
          open_fields: [],
        }),
      };
    }
    if (sub[0] === "create") {
      createdFiles = sub.flatMap((a, idx) =>
        a === "--photo" && sub[idx + 1] ? [sub[idx + 1]!] : [],
      );
      fs.mkdirSync(path.join(draftDir, "measurement"), {
        recursive: true,
        mode: 0o700,
      });
      fs.writeFileSync(path.join(draftDir, "analysis.json"), "{}", {
        mode: 0o600,
      });
      const gridPath = path.join(draftDir, "measurement", "grid-garment.png");
      fs.writeFileSync(gridPath, "grid", { mode: 0o600 });
      const steps = {
        Kategorie: "verified",
        Material: "verified",
        Maße: "needs_review",
        Paketgröße: "verified",
      };
      fs.writeFileSync(
        path.join(draftDir, "steps.json"),
        JSON.stringify(steps),
        {
          mode: 0o600,
        },
      );
      formReady = true;
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          session_dir: draftDir,
          photos_uploaded: 2,
          steps,
          attributes: { condition: "Sehr gut", colors: ["Grau"] },
          package_size: "Klein",
          pending_measurements: {
            overview_photo: createdFiles[0],
            analysis_path: path.join(draftDir, "analysis.json"),
            required_fields: [{ label: "Gesamtlänge" }],
            grid_images: [{ role: "garment", path: gridPath }],
          },
          final_dom: {
            url: "https://www.vinted.de/items/new",
            fields: [],
            buttons: [
              {
                data_testid: "media-select-grid-delete-button-0",
                photo_ref: "r1",
              },
              {
                data_testid: "media-select-grid-delete-button-1",
                photo_ref: "r2",
              },
            ],
            open_options: [],
          },
        }),
      };
    }
    if (sub[0] === "measure") {
      const idx = sub.indexOf("--overlay");
      if (idx >= 0 && sub[idx + 1]) {
        fs.writeFileSync(sub[idx + 1]!, "OVERLAY_PNG_DATA", { mode: 0o600 });
      }
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({ measurements_cm: { Gesamtlänge: 70 } }),
      };
    }
    if (sub[0] === "bridge-exec" && sub[1] === "auto-measurements") {
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({ filled: ["Gesamtlänge"], missing: [] }),
      };
    }
    throw new Error(`Unexpected runner command: ${sub.join(" ")}`);
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "ui-test",
    models: [{ id: "m1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxThinking("Analysiere Fotos und Zollstock…"),
        fauxToolCall("vinted_create", {
          photos: ["photo-1", "photo-2"],
          title: "Wollpullover Grau",
          description: "Weicher Pullover",
          price: "25",
          confirmed: ["price"],
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_measure_and_fill", {
          ruler_marks: [
            { cm: 0, at: [0, 0] },
            { cm: 10, at: [0, 100] },
          ],
          spans: [{ label: "Gesamtlänge", from: [10, 0], to: [10, 700] }],
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Entwurf für grauen Wollpullover bereit.")]),
    fauxAssistantMessage([fauxText("Gerne – Angabe wurde geprüft.")]),
  ]);

  const studio = await startStudioServer({
    repoRoot,
    host: "127.0.0.1",
    port: 0,
    stagingRoot,
    draftsDir,
    bridge: fakeBridge.bridge,
    maxPhotoBytes: 1024,
    previewPhoto: async (file) => {
      const content = fs.readFileSync(file, "utf8");
      if (content === "CORRUPT") throw new Error("Foto ungültig");
      return Buffer.from("PREVIEW:" + content);
    },
    sessionDefaults: {
      provider: "ui-test",
      modelId: "m1",
      models,
      runner,
    },
  });

  t.after(async () => {
    process.env.HOME = previousHome;
    await studio.close();
    await fakeBridge.close();
    fs.rmSync(sandbox, { recursive: true, force: true });
  });

  const login = await rawRequest({
    port: studio.port,
    path: `/?auth=${studio.authToken}`,
  });
  const cookie = login.headers["set-cookie"]![0]!.split(";")[0]!;
  const uiHeaders = { Cookie: cookie, "X-Vinted-UI": "1" };

  // Reject corrupt photo & oversized photo
  const corruptRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/photos",
    headers: { ...uiHeaders, "X-Photo-Name": "bad.jpg" },
    body: "CORRUPT",
  });
  assert.equal(corruptRes.status, 422);

  const tooBigRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/photos",
    headers: { ...uiHeaders, "X-Photo-Name": "huge.jpg" },
    body: Buffer.alloc(2048, 1),
  });
  assert.equal(tooBigRes.status, 413);

  // Upload detail first, overview second, then reorder so overview is #1!
  const up1 = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        method: "POST",
        path: "/api/photos",
        headers: { ...uiHeaders, "X-Photo-Name": "etikett.jpg" },
        body: "IMG_DETAIL",
      })
    ).body.toString("utf8"),
  );
  const up2 = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        method: "POST",
        path: "/api/photos",
        headers: { ...uiHeaders, "X-Photo-Name": "zollstock.jpg" },
        body: "IMG_OVERVIEW",
      })
    ).body.toString("utf8"),
  );
  assert.equal(up2.photos.length, 2);

  const idDetail = up1.photos[0].id as string;
  const idOverview = up2.photos[1].id as string;

  const reordered = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        method: "PUT",
        path: "/api/photos/order",
        headers: { ...uiHeaders, "Content-Type": "application/json" },
        body: JSON.stringify({ ids: [idOverview, idDetail] }),
      })
    ).body.toString("utf8"),
  );
  assert.deepEqual(
    reordered.photos.map((p: { id: string }) => p.id),
    [idOverview, idDetail],
  );

  // Preview endpoint serves sanitized preview bytes
  const prev = await rawRequest({
    port: studio.port,
    path: `/api/photos/${idOverview}/preview`,
    headers: { Cookie: cookie },
  });
  assert.equal(prev.status, 200);
  assert.equal(prev.body.toString("utf8"), "PREVIEW:IMG_OVERVIEW");

  // Start the run
  const startRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/runs/start",
    headers: { ...uiHeaders, "Content-Type": "application/json" },
    body: JSON.stringify({ price: "25", notes: "100% Merinowolle" }),
  });
  assert.equal(startRes.status, 200);

  // Connect SSE and wait until status === "verified"
  const waitForVerifiedSse = () =>
    new Promise<{
      ui: { status: string; draftId: string; hasOverlay: boolean };
      conversation: {
        messages: Array<{ role: string; text: string }>;
        items: Array<{
          kind: string;
          name?: string;
          text?: string;
          summary?: string;
          resultSummary?: string;
          fields?: Array<{ label: string; value: string }>;
        }>;
      };
      photos: Array<{ id: string }>;
    }>((resolve, reject) => {
      const req = http.request(
        {
          host: "127.0.0.1",
          port: studio.port,
          path: "/api/runs/events",
          headers: { Cookie: cookie },
        },
        (res) => {
          let buf = "";
          res.setEncoding("utf8");
          res.on("data", (chunk: string) => {
            buf += chunk;
            const frames = buf.split("\n\n");
            buf = frames.pop() ?? "";
            for (const frame of frames) {
              const dataLine = frame
                .split("\n")
                .find((l) => l.startsWith("data: "));
              if (!dataLine) continue;
              const parsed = JSON.parse(dataLine.slice(6));
              if (parsed.ui?.status === "verified") {
                req.destroy();
                resolve(parsed);
              }
            }
          });
        },
      );
      req.on("error", (err) => {
        if ((err as NodeJS.ErrnoException).code !== "ECONNRESET") reject(err);
      });
      req.end();
    });

  const settled = await waitForVerifiedSse();
  assert.equal(settled.ui.draftId, "draft-ui01");
  assert.equal(settled.ui.hasOverlay, true);
  assert.equal(fs.readFileSync(createdFiles[0]!, "utf8"), "IMG_OVERVIEW");
  assert.equal(fs.readFileSync(createdFiles[1]!, "utf8"), "IMG_DETAIL");

  // Rich live timeline items expose thinking, tool calls (with listing drafts), tool results, and answers!
  const items = settled.conversation.items;
  assert.ok(Array.isArray(items), "Expected conversation.items timeline array");
  assert.ok(
    items.some(
      (it) =>
        it.kind === "thinking" &&
        it.text?.includes("Analysiere Fotos und Zollstock"),
    ),
  );
  const createTool = items.find(
    (it) => it.kind === "tool" && it.name === "vinted_create",
  );
  assert.ok(createTool);
  assert.ok(
    createTool.fields?.some(
      (f) => f.label === "Titel" && f.value === "Wollpullover Grau",
    ),
  );
  assert.ok(
    createTool.fields?.some(
      (f) => f.label === "Beschreibung" && f.value === "Weicher Pullover",
    ),
  );
  assert.match(createTool.resultSummary ?? "", /2 Fotos hochgeladen/);

  const measureTool = items.find(
    (it) => it.kind === "tool" && it.name === "vinted_measure_and_fill",
  );
  assert.ok(measureTool);
  assert.match(measureTool.summary ?? "", /Gesamtlänge/);
  assert.match(measureTool.resultSummary ?? "", /Gesamtlänge: 70 cm/);

  // Verify file mode on staged photo is 0600 on Unix
  if (process.platform !== "win32") {
    const mode = fs.statSync(createdFiles[0]!).mode & 0o777;
    assert.equal(mode, 0o600);
  }

  // Verify overlay endpoint
  const overlayRes = await rawRequest({
    port: studio.port,
    path: "/api/runs/overlay",
    headers: { Cookie: cookie },
  });
  assert.equal(overlayRes.status, 200);
  assert.equal(overlayRes.body.toString("utf8"), "OVERLAY_PNG_DATA");

  // Send follow-up input and simulate F5 reload via fresh SSE connection!
  const inputRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/runs/input",
    headers: { ...uiHeaders, "Content-Type": "application/json" },
    body: JSON.stringify({ text: "Danke!" }),
  });
  assert.equal(inputRes.status, 200);

  const reloaded = await new Promise<{
    conversation: { messages: Array<{ role: string; text: string }> };
    photos: Array<{ id: string }>;
  }>((resolve, reject) => {
    const req = http.request(
      {
        host: "127.0.0.1",
        port: studio.port,
        path: "/api/runs/events",
        headers: { Cookie: cookie },
      },
      (res) => {
        let buf = "";
        res.setEncoding("utf8");
        res.on("data", (chunk: string) => {
          buf += chunk;
          const frames = buf.split("\n\n");
          buf = frames.pop() ?? "";
          for (const frame of frames) {
            const dataLine = frame
              .split("\n")
              .find((l) => l.startsWith("data: "));
            if (!dataLine) continue;
            const parsed = JSON.parse(dataLine.slice(6));
            if (
              parsed.conversation?.messages?.some((m: { text: string }) =>
                m.text.includes("Gerne – Angabe wurde geprüft."),
              )
            ) {
              req.destroy();
              resolve(parsed);
            }
          }
        });
      },
    );
    req.on("error", (err) => {
      if ((err as NodeJS.ErrnoException).code !== "ECONNRESET") reject(err);
    });
    req.end();
  });
  assert.equal(reloaded.photos.length, 2);

  // Reset ("Neuer Artikel") cleans up staging files from disk and restarts the managed bridge!
  assert.equal(fs.existsSync(createdFiles[0]!), true);
  const resetRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/reset",
    headers: uiHeaders,
  });
  assert.equal(resetRes.status, 200);
  assert.equal(fs.existsSync(createdFiles[0]!), false);
  assert.equal(fakeBridge.restarts(), 1);
  // Meanwhile tmp/drafts/draft-ui01 remains untouched as documented!
  assert.equal(fs.existsSync(draftDir), true);
});

test("startManagedBridge supervises real Rust vinted-draft bridge and preserves pairing secret across resets", async (t) => {
  const binaryPath = path.join(
    repoRoot,
    "vinted-draft/target/debug/vinted-draft",
  );
  if (!fs.existsSync(binaryPath)) {
    t.skip("vinted-draft debug binary not built");
    return;
  }

  const sandbox = makeTestTempDir("real-bridge-ui-");
  const previousHome = process.env.HOME;
  const previousToken = process.env.VINTED_BRIDGE_TOKEN;
  process.env.HOME = sandbox;
  delete process.env.VINTED_BRIDGE_TOKEN;

  const bridge = await startManagedBridge({ repoRoot, binaryPath });
  const studio = await startStudioServer({
    repoRoot,
    host: "127.0.0.1",
    port: 0,
    stagingRoot: path.join(sandbox, "staging"),
    bridge,
  });

  t.after(async () => {
    process.env.HOME = previousHome;
    if (previousToken === undefined) delete process.env.VINTED_BRIDGE_TOKEN;
    else process.env.VINTED_BRIDGE_TOKEN = previousToken;
    await studio.close();
    await bridge.stop();
    fs.rmSync(sandbox, { recursive: true, force: true });
  });

  const tokenFile = path.join(sandbox, ".local/state/auto-vinted/bridge.token");
  const firstToken = fs.readFileSync(tokenFile, "utf8").trim();
  const firstInode = fs.lstatSync(tokenFile, { bigint: true }).ino;
  assert.equal(firstToken.length, 64);

  // Violentmonkey hitting Single-Port Studio on `/health` reaches the real Rust bridge!
  const healthBefore = await rawRequest({
    port: studio.port,
    path: "/health",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": firstToken,
      Origin: "https://www.vinted.de",
    },
  });
  assert.equal(healthBefore.status, 200);
  assert.deepEqual(JSON.parse(healthBefore.body.toString("utf8")), {
    ok: true,
  });

  // Trigger "Neuer Artikel" reset via UI API
  const login = await rawRequest({
    port: studio.port,
    path: `/?auth=${studio.authToken}`,
  });
  const cookie = login.headers["set-cookie"]![0]!.split(";")[0]!;
  const reset = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/reset",
    headers: { Cookie: cookie, "X-Vinted-UI": "1" },
  });
  assert.equal(reset.status, 200);

  // After bridge restart: inode rotated (for DraftBinding safety), secret preserved (if .env didn't override), and /health still returns 200!
  const secondToken = fs.readFileSync(tokenFile, "utf8").trim();
  const secondInode = fs.lstatSync(tokenFile, { bigint: true }).ino;
  assert.equal(secondToken, firstToken);
  assert.notEqual(secondInode, firstInode);

  const healthAfter = await rawRequest({
    port: studio.port,
    path: "/health",
    headers: {
      "X-Vinted-Bridge": "1",
      "X-Vinted-Token": firstToken,
      Origin: "https://www.vinted.de",
    },
  });
  assert.equal(healthAfter.status, 200);
});

test("SSE timeline preserves generated title, description, and tool error details when vinted_create fails mid-run", async (t) => {
  const sandbox = makeTestTempDir("ui-tool-err-");
  const previousHome = process.env.HOME;
  process.env.HOME = sandbox;
  const fakeBridge = await startFakeInternalBridge();

  const tokenDir = path.join(sandbox, ".local/state/auto-vinted");
  fs.mkdirSync(tokenDir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(tokenDir, "bridge.token"), "c".repeat(64), {
    mode: 0o600,
  });

  const draftsDir = path.join(sandbox, "drafts");
  fs.mkdirSync(draftsDir, { recursive: true, mode: 0o700 });
  const stagingRoot = path.join(sandbox, "staging");

  const runner: VintedCliRunner = async (args) => {
    const sub = args[1] === "--url" ? [args[0], ...args.slice(3)] : [...args];
    if (sub[0] === "bridge-exec" && sub[1] === "inspect") {
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          detail: "DOM ausgelesen (draft-v2)",
          snapshot: {
            url: "https://www.vinted.de/items/new",
            fields: [],
            buttons: [],
            open_options: [],
            overlays: [],
          },
          open_fields: [],
        }),
      };
    }
    if (sub[0] === "create") {
      return {
        exitCode: 1,
        stderr: "Zeitüberschreitung beim Warten auf Firefox-Userscript\n",
        stdout: "",
      };
    }
    throw new Error(`Unexpected runner command: ${sub.join(" ")}`);
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "ui-err-test",
    models: [{ id: "m1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "Leinenhemd Weiß",
          description: "Luftiges Sommerhemd aus Leinen",
          price: "22",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([
      fauxText("Der Upload wurde wegen einer Zeitüberschreitung abgebrochen."),
    ]),
  ]);

  const studio = await startStudioServer({
    repoRoot,
    host: "127.0.0.1",
    port: 0,
    stagingRoot,
    draftsDir,
    bridge: fakeBridge.bridge,
    previewPhoto: async (file) => fs.readFileSync(file),
    sessionDefaults: {
      provider: "ui-err-test",
      modelId: "m1",
      models,
      runner,
    },
  });

  t.after(async () => {
    process.env.HOME = previousHome;
    await studio.close();
    await fakeBridge.close();
    fs.rmSync(sandbox, { recursive: true, force: true });
  });

  const login = await rawRequest({
    port: studio.port,
    path: `/?auth=${studio.authToken}`,
  });
  const cookie = login.headers["set-cookie"]![0]!.split(";")[0]!;
  const uiHeaders = { Cookie: cookie, "X-Vinted-UI": "1" };

  await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/photos",
    headers: { ...uiHeaders, "X-Photo-Name": "hemd.jpg" },
    body: "IMG_HEMD",
  });

  const startRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/runs/start",
    headers: { ...uiHeaders, "Content-Type": "application/json" },
    body: JSON.stringify({ price: "22" }),
  });
  assert.equal(startRes.status, 200);

  const settled = await new Promise<{
    ui: { status: string };
    conversation: {
      items: Array<{
        kind: string;
        name?: string;
        status?: string;
        isError?: boolean;
        resultSummary?: string;
        fields?: Array<{ label: string; value: string }>;
      }>;
    };
  }>((resolve, reject) => {
    const req = http.request(
      {
        host: "127.0.0.1",
        port: studio.port,
        path: "/api/runs/events",
        headers: { Cookie: cookie },
      },
      (res) => {
        let buf = "";
        res.setEncoding("utf8");
        res.on("data", (chunk: string) => {
          buf += chunk;
          const frames = buf.split("\n\n");
          buf = frames.pop() ?? "";
          for (const frame of frames) {
            const dataLine = frame
              .split("\n")
              .find((l) => l.startsWith("data: "));
            if (!dataLine) continue;
            const parsed = JSON.parse(dataLine.slice(6));
            if (
              parsed.ui?.status === "review" ||
              parsed.ui?.status === "failed"
            ) {
              req.destroy();
              resolve(parsed);
            }
          }
        });
      },
    );
    req.on("error", (err) => {
      if ((err as NodeJS.ErrnoException).code !== "ECONNRESET") reject(err);
    });
    req.end();
  });

  const failedCreate = settled.conversation.items.find(
    (it) => it.kind === "tool" && it.name === "vinted_create",
  );
  assert.ok(failedCreate);
  assert.equal(failedCreate.status, "error");
  assert.equal(failedCreate.isError, true);
  assert.ok(
    failedCreate.fields?.some(
      (f) => f.label === "Titel" && f.value === "Leinenhemd Weiß",
    ),
  );
  assert.ok(
    failedCreate.fields?.some(
      (f) =>
        f.label === "Beschreibung" &&
        f.value === "Luftiges Sommerhemd aus Leinen",
    ),
  );
  assert.match(
    failedCreate.resultSummary ?? "",
    /Formular und Verbindung prüfen/,
  );
});

test("POST /api/runs/abort stops active run, restarts bridge, preserves photos, and unblocks immediate restart", async (t) => {
  const sandbox = makeTestTempDir("ui-abort-restart-");
  const previousHome = process.env.HOME;
  process.env.HOME = sandbox;
  const fakeBridge = await startFakeInternalBridge();

  const tokenDir = path.join(sandbox, ".local/state/auto-vinted");
  fs.mkdirSync(tokenDir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(tokenDir, "bridge.token"), "e".repeat(64), {
    mode: 0o600,
  });

  const draftsDir = path.join(sandbox, "drafts");
  fs.mkdirSync(draftsDir, { recursive: true, mode: 0o700 });
  const stagingRoot = path.join(sandbox, "staging");

  let createCalls = 0;
  let releaseFirstCreate: (() => void) | undefined;
  const firstCreateStarted = new Promise<void>((resolve) => {
    releaseFirstCreate = resolve;
  });
  let unblockStuckCreate: (() => void) | undefined;

  const runner: VintedCliRunner = async (args) => {
    const sub = args[1] === "--url" ? [args[0], ...args.slice(3)] : [...args];
    if (sub[0] === "bridge-exec" && sub[1] === "inspect") {
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          detail: "DOM ausgelesen (draft-v2)",
          snapshot: {
            url: "https://www.vinted.de/items/new",
            fields: [],
            buttons: [],
            open_options: [],
            overlays: [],
          },
          open_fields: [],
        }),
      };
    }
    if (sub[0] === "create") {
      createCalls++;
      if (createCalls === 1) {
        releaseFirstCreate?.();
        await new Promise<void>((resolve) => {
          unblockStuckCreate = resolve;
        });
        return { exitCode: 1, stderr: "aborted", stdout: "" };
      }
      return { exitCode: 1, stderr: "Formular nicht leer", stdout: "" };
    }
    throw new Error(`Unexpected command: ${sub.join(" ")}`);
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "ui-abort",
    models: [{ id: "m1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "Jacke",
          description: "Warm",
          price: "30",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Run 1 Ende")]),
    fauxAssistantMessage([fauxText("Run 2 erfolgreich gestartet!")]),
  ]);

  const studio = await startStudioServer({
    repoRoot,
    host: "127.0.0.1",
    port: 0,
    stagingRoot,
    draftsDir,
    bridge: fakeBridge.bridge,
    previewPhoto: async (file) => fs.readFileSync(file),
    sessionDefaults: {
      provider: "ui-abort",
      modelId: "m1",
      models,
      runner,
    },
  });

  t.after(async () => {
    unblockStuckCreate?.();
    process.env.HOME = previousHome;
    await studio.close();
    await fakeBridge.close();
    fs.rmSync(sandbox, { recursive: true, force: true });
  });

  const login = await rawRequest({
    port: studio.port,
    path: `/?auth=${studio.authToken}`,
  });
  const cookie = login.headers["set-cookie"]![0]!.split(";")[0]!;
  const uiHeaders = { Cookie: cookie, "X-Vinted-UI": "1" };

  await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/photos",
    headers: { ...uiHeaders, "X-Photo-Name": "jacke.jpg" },
    body: "IMG_JACKE",
  });

  const start1 = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/runs/start",
    headers: { ...uiHeaders, "Content-Type": "application/json" },
    body: JSON.stringify({ price: "30" }),
  });
  assert.equal(start1.status, 200);

  await firstCreateStarted;
  unblockStuckCreate?.();

  // Clicking Stop aborts & closes the session, restarts the bridge, and keeps staged photos ready!
  const abortRes = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/runs/abort",
    headers: uiHeaders,
  });
  assert.equal(abortRes.status, 200);
  assert.equal(fakeBridge.restarts(), 1);

  const afterStop = JSON.parse(
    (
      await rawRequest({
        port: studio.port,
        path: "/api/status",
        headers: { Cookie: cookie },
      })
    ).body.toString("utf8"),
  );
  assert.equal(afterStop.hasSession, false);
  assert.equal(afterStop.photos.length, 1);

  // A second start immediately succeeds without 409 session conflict!
  const start2 = await rawRequest({
    port: studio.port,
    method: "POST",
    path: "/api/runs/start",
    headers: { ...uiHeaders, "Content-Type": "application/json" },
    body: JSON.stringify({ price: "30" }),
  });
  assert.equal(start2.status, 200);
});
