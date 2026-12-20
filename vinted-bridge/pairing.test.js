const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { spawn, spawnSync } = require("node:child_process");
const { once } = require("node:events");
const root = path.resolve(__dirname, "..");
const binary = path.join(root, "vinted-draft/target/debug/vinted-draft");
const token = "aB".repeat(32);

test("bridge uses .env, prefers the process environment and rejects invalid configured secrets", async (t) => {
  fs.mkdirSync(path.join(root, "tmp"), { recursive: true });
  const home = fs.mkdtempSync(path.join(root, "tmp/pair-"));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  // Run the real launcher from outside the crate without using the developer's .env.
  const crate = path.join(home, "vinted-draft");
  const script = path.join(home, "scripts/start-bridge.sh");
  fs.mkdirSync(path.dirname(script));
  fs.copyFileSync(path.join(root, "scripts/start-bridge.sh"), script);
  fs.mkdirSync(path.join(crate, "target/debug"), { recursive: true });
  fs.symlinkSync(binary, path.join(crate, "target/debug/vinted-draft"));
  fs.writeFileSync(path.join(crate, ".env"), `VINTED_BRIDGE_TOKEN=${token}\n`);
  const args = [script];
  const baseEnv = {
    HOME: home,
    PATH: process.env.PATH,
    BRIDGE_ADDR: "127.0.0.1:0",
  };
  const file = path.join(home, ".local/state/auto-vinted/bridge.token");
  for (const value of ["", "short-secret", "g".repeat(64)]) {
    const result = spawnSync("bash", args, {
      cwd: home,
      env: { ...baseEnv, VINTED_BRIDGE_TOKEN: value },
      timeout: 2000,
      encoding: "utf8",
    });
    assert.equal(result.status, 1);
    assert.match(result.stderr, /Bridge-Schlüssel/);
    if (value) assert.ok(!result.stderr.includes(value));
    assert.ok(!fs.existsSync(file));
  }
  for (const env of [
    baseEnv,
    { ...baseEnv, VINTED_BRIDGE_TOKEN: "c".repeat(64) },
  ]) {
    const server = spawn("bash", args, { cwd: home, env, timeout: 3000 });
    let logs = "";
    try {
      for await (const chunk of server.stderr) {
        logs += chunk;
        if (logs.includes("bridge.token")) break;
      }
      assert.ok(logs.includes("bridge.token"));
      const expected = env.VINTED_BRIDGE_TOKEN ?? token;
      assert.equal(fs.readFileSync(file, "utf8"), expected);
      assert.ok(!logs.includes(expected));
    } finally {
      if (server.exitCode === null && !server.signalCode) {
        const close = once(server, "close");
        server.kill();
        await close;
      }
    }
  }
});

test("Violentmonkey remembers pairing, reports reconnection and forgets the token", async () => {
  const storage = new Map();
  const requests = [];
  const source = fs.readFileSync(
    path.join(__dirname, "vinted-bridge.user.js"),
    "utf8",
  );
  const launches = [];
  function open(hash = "") {
    const menu = new Map();
    const status = {};
    let tick;
    const shadowRoot = {
      querySelector: (id) => (id === "#vd-status" ? status : { style: {} }),
    };
    const panel = {
      style: {},
      attachShadow: (opts) => {
        assert.equal(opts.mode, "closed");
        return shadowRoot;
      },
    };
    const window = {
      location: new URL("https://www.vinted.de/items/new" + hash),
      prompt: () => token,
      setTimeout: (fn) => {
        tick = fn;
      },
    };
    vm.runInNewContext(
      source.replace(
        "function watchPortals(setStatus) {",
        "function watchPortals(setStatus) {return;",
      ),
      {
        window,
        crypto,
        document: {
          getElementById: () => null,
          querySelector: () => ({}),
          createElement: () => panel,
          body: { appendChild() {} },
        },
        GM_registerMenuCommand: (name, fn) => menu.set(name, fn),
        GM_setValue: (k, v) => storage.set(k, v),
        GM_getValue: (k, d) => storage.get(k) ?? d,
        GM_deleteValue: (k) => storage.delete(k),
        GM_xmlhttpRequest: (req) => {
          launches.push(req.headers["X-Vinted-Launch"]);
          requests.push(req.headers["X-Vinted-Token"]);
          req.onload({ status: 204 });
        },
      },
    );
    return { menu, status, window, poll: () => tick() };
  }
  const first = open();
  await new Promise(setImmediate);
  assert.equal(requests.length, 0);
  const pair = first.menu.get("Entwurfs-Bridge koppeln");
  pair();
  await first.poll();
  assert.match(first.status.textContent, /Verbunden/);
  for (const bad of [null, "short"]) {
    first.window.prompt = () => bad;
    pair();
  }
  const ticket = "a".repeat(32);
  const next = open("#auto-vinted-" + ticket);
  await new Promise(setImmediate);
  assert.deepEqual(launches, [undefined, ticket]);
  assert.deepEqual(requests, [token, token]);
  next.menu.get("Bridge entkoppeln")();
  assert.equal(storage.size, 0);
  await next.poll();
  await first.poll();
  open();
  await new Promise(setImmediate);
  assert.equal(requests.length, 2);
});

test("userscript warns on server version mismatch and exposes update menu command", async () => {
  const storage = new Map([["bridgeToken", token]]);
  const sentVersions = [];
  const openedUrls = [];
  let serverVersionHeader = "x-vinted-bridge-version: 9.9.9\r\n";
  const source = fs.readFileSync(
    path.join(__dirname, "vinted-bridge.user.js"),
    "utf8",
  );
  const currentVersion = source.match(/^\/\/ @version\s+(\S+)/m)[1];

  const menu = new Map();
  const status = {};
  const dot = { style: {} };
  let tick;
  const shadowRoot = {
    querySelector: (id) => (id === "#vd-status" ? status : dot),
  };
  const panel = {
    style: {},
    attachShadow: () => shadowRoot,
  };
  const window = {
    location: new URL("https://www.vinted.de/items/new"),
    open: (...args) => openedUrls.push(args),
    setTimeout: (fn) => {
      tick = fn;
    },
  };

  vm.runInNewContext(
    source.replace(
      "function watchPortals(setStatus) {",
      "function watchPortals(setStatus) {return;",
    ),
    {
      window,
      crypto,
      document: {
        getElementById: () => null,
        createElement: () => panel,
        body: { appendChild() {} },
      },
      GM_registerMenuCommand: (name, fn) => menu.set(name, fn),
      GM_setValue: (k, v) => storage.set(k, v),
      GM_getValue: (k, d) => storage.get(k) ?? d,
      GM_deleteValue: (k) => storage.delete(k),
      GM_xmlhttpRequest: (req) => {
        sentVersions.push(req.headers["X-Vinted-Bridge-Version"]);
        req.onload({
          status: 204,
          responseHeaders: serverVersionHeader,
        });
      },
    },
  );

  await new Promise(setImmediate);
  assert.equal(sentVersions[0], currentVersion);
  assert.match(status.textContent, /Update verfügbar \(v9\.9\.9\)/);
  assert.equal(dot.style.background, "#f59e0b");

  const updateCmd = menu.get("Userscript aktualisieren");
  assert.equal(typeof updateCmd, "function");
  updateCmd();
  assert.deepEqual(openedUrls, [
    [
      "http://127.0.0.1:4720/vinted-bridge.user.js",
      "_blank",
      "noopener,noreferrer",
    ],
  ]);

  // Once Violentmonkey updates (or server matches current version), status returns to green.
  serverVersionHeader = `x-vinted-bridge-version: ${currentVersion}\r\n`;
  await tick();
  assert.equal(status.textContent, "Verbunden – warte auf Auftrag.");
  assert.equal(dot.style.background, "#10b981");
});
