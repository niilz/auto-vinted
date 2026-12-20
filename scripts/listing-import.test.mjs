import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";

const source = await readFile(
  new URL("../firefox-import/read.js", import.meta.url),
  "utf8",
);
const background = await readFile(
  new URL("../firefox-import/background.js", import.meta.url),
  "utf8",
);

test("only navigates its newly created import tab, sequentially and without passing the key into the page", async () => {
  let url;
  const visited = [];
  const config = { member: "42", key: "test-secret" };
  const responses = [{ next: "101" }, { next: null }];
  const tabs = {
    create: async (options) => {
      url = options.url;
      visited.push(url);
      return { id: 7 };
    },
    get: async (id) => {
      assert.equal(id, 7);
      return { status: "complete", url };
    },
    update: async (id, options) => {
      assert.equal(id, 7);
      url = options.url;
      visited.push(url);
    },
    executeScript: async (id, options) => {
      assert.equal(id, 7);
      assert.equal(options.file, "read.js");
      return [{ member: "42" }];
    },
  };
  let badge;
  await vm.runInNewContext(background, {
    config,
    URL,
    AbortSignal,
    setTimeout: (resolve) => resolve(),
    browser: {
      tabs,
      browserAction: {
        setBadgeText: async ({ text }) => {
          badge = text;
        },
      },
    },
    fetch: async (target, options) => {
      assert.equal(target, "http://127.0.0.1:4720/import");
      assert.equal(options.headers["X-Import-Key"], config.key);
      assert.equal(options.redirect, "error");
      return Response.json(responses.shift());
    },
  });
  assert.equal(badge, "OK");
  assert.deepEqual(visited, [
    "https://www.vinted.de/member/42",
    "https://www.vinted.de/items/101",
  ]);
});

const profile = "https://www.vinted.de/member/42";
const item = "https://www.vinted.de/items/101-hemd";
function inspect(url, links, text = "Kleiderschrank", ready = true) {
  const main = {
    querySelectorAll: () => links.map((href) => ({ href })),
    cloneNode: () => ({
      querySelectorAll: () => [],
      outerHTML: "<main>Hemd</main>",
    }),
  };
  return vm.runInNewContext(source, {
    URL,
    location: new URL(url),
    document: {
      readyState: ready ? "complete" : "loading",
      body: { innerText: text },
      querySelector: (selector) => (selector === "main" ? main : null),
    },
  });
}
test("reads listing links only from a loaded profile, never from a login page or challenge", () => {
  const result = inspect(profile, [
    item,
    item + "?tracking=test",
    "https://other.invalid/items/123",
    "https://www.vinted.de/items/new",
  ]);
  assert.deepEqual([...result.items], ["101"]);
  assert.equal(result.member, "42");
  assert.equal(inspect(profile, [item], "Captcha").stop, true);
  assert.equal(
    inspect("https://www.vinted.de/member/login", [item]).stop,
    true,
  );
  assert.equal(inspect(profile, [item], "", false).wait, true);
});
test("article requires an unambiguous seller, and reports numeric IDs only", () => {
  const result = inspect(item, [profile, profile + "-name?source=listing"]);
  assert.equal(result.member, "42");
  assert.equal(result.item, "101");
  assert.equal(result.html, "<main>Hemd</main>");
  assert.ok(!inspect(item, []).html);
  assert.ok(!inspect(item, [profile, "https://www.vinted.de/member/43"]).html);
  assert.equal(inspect("https://example.com/items/101", [profile]).stop, true);
});
