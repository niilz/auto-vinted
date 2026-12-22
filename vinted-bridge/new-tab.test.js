const { test } = require("node:test");
const assert = require("node:assert/strict");
const { spawn, execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { once } = require("node:events");
const { setTimeout: wait } = require("node:timers/promises");
const path = require("node:path");
const fs = require("node:fs");

test(
  "real bridge opens two isolated runs, keeps the old tabs parked and scopes the extension credential",
  { timeout: 15000 },
  async (t) => {
    const root = path.resolve(__dirname, "..");
    const home = fs.mkdtempSync(path.join(root, "tmp", "new-tab-"));
    const bin = path.join(root, "vinted-draft/target/debug/vinted-draft");
    const server = spawn(
      bin,
      ["bridge", "--addr", "127.0.0.1:0", "--out-dir", home],
      { cwd: home, env: { HOME: home } },
    );
    t.after(async () => {
      if (server.exitCode === null) {
        const close = once(server, "close");
        server.kill();
        await close;
      }
      fs.rmSync(home, { recursive: true, force: true });
    });
    let logs = "";
    server.stderr.on("data", (s) => (logs += s));
    for (let i = 0; i < 200 && !logs.includes("bridge.token"); i++)
      await wait(10);
    const url = logs.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0];
    assert.ok(url);
    const read = (name) =>
      fs.readFileSync(
        path.join(home, ".local/state/auto-vinted", name + ".token"),
        "utf8",
      );
    const token = read("bridge"),
      opener = read("tabs");
    assert.ok(token !== opener && !logs.includes(opener));
    const exec = (run, action) =>
      promisify(execFile)(
        bin,
        ["bridge-exec", "--url", url, "--timeout-secs", "3", action],
        { cwd: home, env: { HOME: home, VINTED_RUN_ID: run } },
      );
    const browser = (tab, ticket = "") => ({
      "X-Vinted-Tab": tab,
      "X-Vinted-Launch": ticket,
      "X-Vinted-Token": token,
    });
    const request = (endpoint, headers, body) =>
      fetch(url + endpoint, {
        headers: { "X-Vinted-Bridge": "1", ...headers },
        method: body ? "POST" : "GET",
        body,
      });
    const extension = {
      "X-Vinted-Token": opener,
      Origin: "moz-extension://01234567-1234-1234-1234-0123456789ab",
    };
    assert.equal(
      (
        await request("/commands/next", {
          "X-Vinted-Token": opener,
          "X-Vinted-Tab": "alien",
        })
      ).status,
      403,
    );
    assert.equal(
      (
        await request(
          "/tabs/next",
          { ...extension, Origin: "https://example.com" },
          "{}",
        )
      ).status,
      403,
    );
    let old = browser("original");
    assert.equal((await request("/commands/next", old)).status, 204);
    for (const run of ["first", "second"]) {
      const started = exec(run, "open-tab").catch((error) => error);
      let ticket;
      for (let i = 0; i < 100 && !ticket; i++) {
        const response = await request("/tabs/next", extension, "{}");
        if (response.status === 200) ticket = (await response.json()).ticket;
        else {
          assert.equal(response.status, 204);
          await wait(15);
        }
      }
      assert.match(ticket, /^[a-f0-9]{32}$/);
      assert.equal((await request("/tabs/next", extension, "{}")).status, 204);
      assert.equal((await request("/commands/next", old)).status, 409);
      const current = browser(run, ticket);
      let job;
      for (let i = 0; i < 50 && !job; i++) {
        const response = await request("/commands/next", current);
        if (response.status === 200) job = await response.json();
        else await wait(10);
      }
      assert.equal(job.command.op, "inspect_dom");
      assert.equal(
        (await request("/commands/next", browser("copy", ticket))).status,
        409,
      );
      const snapshot = {
        url: `https://www.vinted.de/items/new#auto-vinted-${ticket}`,
        title: "Vinted",
        captured_at: "now",
        fields: [
          "title--input",
          "description--input",
          "price-input--input",
        ].map((data_testid) => ({ data_testid, value: "" })),
      };
      const body = JSON.stringify({
        id: job.id,
        ok: true,
        detail: "DOM ausgelesen (draft-v2)",
        snapshot,
      });
      assert.equal((await request("/commands/result", old, body)).status, 409);
      assert.equal(
        (await request("/commands/result", current, body)).status,
        200,
      );
      const result = await started;
      assert.equal(result.code, undefined, result.stderr);
      assert.equal(JSON.parse(result.stdout).snapshot.url, snapshot.url);
      await assert.rejects(exec("other", "open-tab"));
      await exec(run, "finish-tab");
      assert.equal((await request("/commands/next", current)).status, 409);
      old = current;
    }
  },
);
