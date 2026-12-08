const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const source = fs.readFileSync(__dirname + "/vinted-bridge.user.js", "utf8");
function load(context, injection) {
  vm.runInNewContext(
    source.replace(
      "  function mountPanel()",
      injection + "\n  function mountPanel()",
    ),
    context,
  );
}

// A portalled menu has no dropdown class, no form ancestry and no role=option.
// This minimal DOM fixture deliberately exposes it only through the Radix wrapper.
test("extracts fixed Radix portal buttons outside the form", () => {
  const option = {
    textContent: "Herren",
    tagName: "BUTTON",
    value: "",
    closest: () => null,
    contains: (el) => el === option,
    querySelector: () => null,
    getAttribute: (name) => (name === "data-testid" ? "catalog-men" : null),
    getBoundingClientRect: () => ({ width: 200, height: 40 }),
  };
  const portal = {
    ...option,
    textContent: "Herren Damen",
    tagName: "DIV",
    contains: (el) => el === option || el === container,
    querySelectorAll: (selector) =>
      selector.includes("button") ? [container, option] : [],
  };
  const container = {
    ...portal,
    getAttribute: (name) => (name === "data-testid" ? "category-list" : null),
  };
  const context = {
    window: {
      getComputedStyle: () => ({ display: "block", position: "fixed" }),
      location: { href: "https://www.vinted.de/items/new" },
    },
    document: {
      title: "Vinted",
      readyState: "loading",
      addEventListener() {},
      querySelectorAll: (selector) =>
        selector === "[data-radix-popper-content-wrapper]" ? [portal] : [],
    },
  };
  load(context, "globalThis.snapshot = extractDomSnapshot;");
  const result = context.snapshot("test");
  assert.equal(
    result.open_options.length,
    1,
    "menu container must not be a choice",
  );
  assert.equal(result.open_options[0]?.text, "Herren");
  assert.equal(result.open_options[0]?.data_testid, "catalog-men");
  assert.equal(result.overlays[0]?.text, "Herren Damen");
});

test("captures menu before focus loss, deduplicates and never executes a command", async () => {
  const sent = [],
    timers = [],
    statuses = [];
  let callback;
  const context = {
    current: {
      overlays: [{ text: "Herren Damen" }],
      open_options: [{ text: "Herren" }],
    },
    sent,
    statuses,
    MutationObserver: class {
      constructor(fn) {
        callback = fn;
      }
      observe() {}
    },
    window: {
      setTimeout(fn) {
        timers.push(fn);
        return timers.length;
      },
      clearTimeout() {},
    },
    document: { body: {}, readyState: "loading", addEventListener() {} },
  };
  load(
    context,
    `
    extractDomSnapshot = () => current;
    bridgeRequest = async (method, path, body) => sent.push({method,path,body});
    globalThis.start = watchPortals;
  `,
  );
  context.start((msg) => statuses.push(msg));
  // Repeated UI mutations must not queue repeated snapshots.
  callback();
  callback();
  assert.equal(timers.length, 1);
  // Closing the dropdown before the debounce expires must not erase the capture.
  context.current = { overlays: [], open_options: [] };
  callback();
  await timers.shift()();
  assert.equal(sent.length, 1);
  assert.equal(sent[0].method, "POST");
  assert.equal(sent[0].path, "/dom");
  assert.equal(sent[0].body.open_options[0].text, "Herren");
  context.current = {
    overlays: [{ text: "Kleidung Schuhe" }],
    open_options: [{ text: "Kleidung" }],
  };
  callback();
  await timers.shift()();
  assert.equal(sent.length, 2);
});

test("failed automatic snapshot reports an error instead of hiding it", async () => {
  const timers = [],
    messages = [];
  const context = {
    MutationObserver: class {
      observe() {}
    },
    window: {
      setTimeout(fn) {
        timers.push(fn);
      },
      clearTimeout() {},
    },
    document: { body: {}, readyState: "loading", addEventListener() {} },
  };
  load(
    context,
    `
    extractDomSnapshot = () => ({overlays: [{text: 'Herren'}], open_options: []});
    bridgeRequest = async () => {throw new Error('offline');};
    globalThis.start = watchPortals;
  `,
  );
  context.start((msg) => messages.push(msg));
  await timers[0]();
  assert.match(messages.at(-1), /offline/);
});
