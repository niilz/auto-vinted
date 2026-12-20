const { test } = require("node:test");
const assert = require("node:assert/strict");
const { spawn, execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { once } = require("node:events");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { setTimeout: wait } = require("node:timers/promises");
const root = path.resolve(__dirname, "..");
const binary = path.join(
  root,
  "vinted-draft",
  "target",
  "debug",
  "vinted-draft",
);

// Exercise the real compiled client, authenticated HTTP server and userscript.
// Only the browser APIs and the Vinted page are simulated. No real account or model.
test(
  "paired browser fills text, attaches a sanitized photo and refuses another run",
  { timeout: 15000 },
  async (t) => {
    fs.mkdirSync(path.join(root, "tmp"), { recursive: true });
    const home = fs.mkdtempSync(path.join(root, "tmp", "bridge-test-"));
    const env = { HOME: home, VINTED_RUN_ID: "first" };
    const cwd = path.join(home, "vinted-draft");
    fs.mkdirSync(cwd);
    const options = { env, cwd, timeout: 5000 };
    const server = spawn(
      binary,
      ["bridge", "--addr", "127.0.0.1:0", "--out-dir", path.join(home, "dom")],
      { cwd: home, env },
    );
    t.after(async () => {
      if (server.exitCode === null && !server.signalCode) {
        const close = once(server, "close");
        server.kill();
        await close;
      }
      fs.rmSync(home, { recursive: true, force: true });
    });
    let logs = "";
    server.stderr.setEncoding("utf8").on("data", (s) => (logs += s));
    for (let i = 0; i < 200 && !logs.includes("bridge.token"); i++)
      await wait(10);
    const url = logs.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0];
    assert.ok(url, logs);
    const token = fs.readFileSync(
      path.join(home, ".local/state/auto-vinted/bridge.token"),
      "utf8",
    );
    assert.ok(!logs.includes(token));
    const input = { files: [], dispatchEvent() {} };
    const title = {
      tagName: "INPUT",
      value: "",
      getAttribute: () => null,
      closest: () => null,
      hasAttribute: () => false,
      matches: () => true,
      focus() {},
      scrollIntoView() {},
      dispatchEvent() {},
      getBoundingClientRect: () => ({ width: 100, height: 20 }),
    };
    const attempts = [];
    function field(name, props = {}) {
      return {
        ...title,
        getAttribute: (key) => (key === "data-testid" ? name : null),
        ...props,
      };
    }
    const listing = field("title--input");
    const description = field("description--input", { tagName: "TEXTAREA" });
    const price = field("price-input--input", {
      blur() {
        attempts.push(this.value);
        this.value = /^\d+$/.test(this.value) ? this.value + ",00 €" : "NaN €";
      },
    });
    const controls = [listing, description, price];
    const context = {
      token,
      File,
      Event,
      crypto,
      atob,
      CSS: { escape: (v) => v },
      window: {
        location: new URL("https://www.vinted.de/items/new"),
        HTMLTextAreaElement: class {},
        getComputedStyle: () => ({}),
        HTMLInputElement: class {},
      },
      document: {
        readyState: "loading",
        addEventListener() {},
        title: "Vinted",
        querySelector: (s) =>
          s.includes("add-photos-input")
            ? input
            : (controls.find((c) =>
                s.includes(c.getAttribute("data-testid")),
              ) ?? null),
        querySelectorAll: (s) =>
          s.startsWith("input, textarea, select") ? controls : [],
        getElementById: () => null,
      },
      DataTransfer: class {
        files = [];
        items = { add: (file) => this.files.push(file) };
      },
      GM_getValue: () => token,
      GM_xmlhttpRequest: async (req) => {
        try {
          const response = await fetch(req.url, {
            method: req.method,
            headers: req.headers,
            body: req.data,
            redirect: "error",
          });
          req.onload({
            status: response.status,
            responseText: await response.text(),
          });
        } catch {
          req.onerror();
        }
      },
    };
    const source = fs
      .readFileSync(path.join(__dirname, "vinted-bridge.user.js"), "utf8")
      .replaceAll("http://127.0.0.1:4720", url)
      .replace(
        "  function mountPanel()",
        `sessionToken=token; sleep=async()=>{};Object.assign(globalThis,{bridgeRequest,executeCommand,extractDomSnapshot});\n  function mountPanel()`,
      );
    vm.runInNewContext(source, context);
    async function run(args) {
      let done = false;
      const child = promisify(execFile)(
        binary,
        [args[0], "--url", url, ...args.slice(1)],
        options,
      )
        .then(
          (r) => r,
          (err) => err,
        )
        .finally(() => (done = true));
      while (!done) {
        const job = await context.bridgeRequest("GET", "/commands/next");
        if (job) {
          let result;
          try {
            result = {
              ok: true,
              ...(await context.executeCommand(job.command)),
            };
          } catch (error) {
            result = {
              ok: false,
              detail: error.message,
              snapshot: context.extractDomSnapshot("failed"),
            };
          }
          await context.bridgeRequest("POST", "/commands/result", {
            id: job.id,
            ...result,
          });
        }
        await wait(10);
      }
      return child;
    }
    const full = "Blaue Jacke mit Kapuze. ".repeat(7) + "\n\nFür den Herbst.";
    const result = await run([
      "create",
      "--title",
      "Blaue Jacke",
      "--description",
      full,
      "--price",
      "18",
    ]);
    assert.equal(result.code, undefined, result.stderr);
    assert.equal(listing.value, "Blaue Jacke");
    assert.equal(description.value, full);
    assert.equal(price.value, "18,00 €");
    assert.deepEqual(attempts, ["18"]);
    assert.equal(JSON.parse(result.stdout).steps.Preis, "verified");
    const observed = JSON.parse((await run(["bridge-exec", "inspect"])).stdout);
    assert.equal(observed.snapshot.fields[1].value, full);
    assert.equal(observed.detail, "DOM ausgelesen (draft-v2)");
    assert.equal(JSON.parse(result.stdout).draft_saved, false);
    // A category change can replace the whole field set. Never keep a fixed
    // shirt/jeans catalog in the implementation or reuse stale handles.
    for (const [category, measurements] of [
      ["Hemd", ["Schulterweite", "Ärmellänge"]],
      ["Jeans", ["Bundweite", "Innenbeinlänge"]],
      ["Schal", []],
    ]) {
      controls.splice(
        3,
        controls.length,
        ...measurements.map((name, i) =>
          field(`measurement-${category}-${i}--input`, {
            required: true,
            getAttribute: (key) =>
              key === "data-testid"
                ? `measurement-${category}-${i}--input`
                : key === "aria-label"
                  ? name
                  : null,
          }),
        ),
      );
      const current = JSON.parse(
        (await run(["bridge-exec", "inspect"])).stdout,
      );
      assert.deepEqual(
        current.open_fields.map((f) => f.label),
        measurements,
      );
    }
    const photo = path.join(home, "private.ppm");
    fs.writeFileSync(photo, "P3\n2 1\n255\n255 0 0 0 255 0\n");
    const attached = await run(["bridge-exec", "photo", photo]);
    assert.equal(attached.code, undefined, attached.stderr);
    assert.equal(input.files[0].name, "photo.jpg");
    assert.equal(input.files[0].type, "image/jpeg");
    const repeated = await run(["create", "--title", "Zweiter Artikel"]);
    assert.notEqual(repeated.code, undefined);
    assert.equal(listing.value, "Blaue Jacke");
    await assert.rejects(
      promisify(execFile)(binary, ["bridge-exec", "--url", url, "inspect"], {
        ...options,
        env: { ...env, VINTED_RUN_ID: "second" },
      }),
      (err) => err.stderr.includes("wrong_run"),
    );
    assert.deepEqual(fs.readdirSync(path.join(home, "dom")), []);
  },
);
