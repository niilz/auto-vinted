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

test("package selection is observable on fields even without a button", () => {
  const radio = {
    tagName: "INPUT",
    checked: true,
    closest: () => null,
    hasAttribute: () => false,
    getAttribute: (key) =>
      ({
        "data-testid": "1-package-size--cell",
        type: "radio",
        "aria-label": "Klein",
      })[key] ?? null,
    getBoundingClientRect: () => ({ width: 24, height: 24 }),
  };
  const context = {
    window: {
      getComputedStyle: () => ({ display: "block" }),
      location: { href: "https://www.vinted.de/items/new" },
    },
    document: {
      title: "Vinted",
      readyState: "loading",
      addEventListener() {},
      querySelectorAll: (s) => (s.startsWith("input, textarea") ? [radio] : []),
    },
  };
  load(context, "globalThis.snapshot=extractDomSnapshot;");
  assert.equal(context.snapshot("test").fields[0].selected, true);
  radio.checked = false;
  assert.equal(context.snapshot("test").fields[0].selected, false);
});

test("recommended presentation cell is captured with its clean label and live radio state", () => {
  const radio = { checked: true };
  const text = (plain, extra) => ({
    cloneNode: () => {
      let content = plain + extra;
      return {
        get textContent() {
          return content;
        },
        querySelectorAll: () => [
          {
            remove() {
              content = plain;
            },
          },
        ],
      };
    },
  });
  const cell = {
    tagName: "DIV",
    textContent:
      "EmpfohlenKleinFür Artikel, die in einen großen Umschlag passen.Infos zu Größen und Entschädigungen",
    closest: () => null,
    getAttribute: (key) =>
      ({ "data-testid": "1-package-size--cell", role: "presentation" })[key] ??
      null,
    getBoundingClientRect: () => ({ width: 200, height: 45 }),
    querySelector: (s) =>
      s.includes("--title")
        ? text("Klein", "Empfohlen")
        : s.includes("--content")
          ? text(
              "Für Artikel, die in einen großen Umschlag passen.",
              "Infos zu Größen und Entschädigungen",
            )
          : s.includes(":checked") && radio.checked
            ? radio
            : null,
  };
  const nested = {
    tagName: "INPUT",
    closest: (s) => (s.includes("-package-size--cell") ? cell : null),
    hasAttribute: () => false,
    getAttribute: (key) =>
      ({
        type: "radio",
        "data-testid": "package_type_selector_1--input",
        "aria-label": "Klein",
      })[key] ?? null,
    getBoundingClientRect: cell.getBoundingClientRect,
  };
  const context = {
    window: {
      getComputedStyle: () => ({ display: "block" }),
      location: { href: "https://www.vinted.de/items/new" },
    },
    document: {
      title: "Vinted",
      readyState: "loading",
      addEventListener() {},
      querySelectorAll: (s) =>
        s.startsWith("input, textarea")
          ? [nested]
          : s.includes('[data-testid$="-package-size--cell"]')
            ? [cell]
            : [],
    },
  };
  load(context, "globalThis.snapshot=extractDomSnapshot;");
  const snap = context.snapshot("test");
  const [small] = snap.buttons;
  assert.equal(small?.data_testid, "1-package-size--cell");
  assert.equal(small.label, "Klein");
  assert.equal(
    small.description,
    "Für Artikel, die in einen großen Umschlag passen.",
  );
  assert.equal(small.selected, true);
  assert.equal(snap.fields.length, 0);
  radio.checked = false;
  assert.equal(context.snapshot("test").buttons[0].selected, false);
});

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

test("collects structural ancestor data-testid context only for Vinted reload prompts", () => {
  const widget = {
    getAttribute: (name) =>
      name === "data-testid" ? "package-size-widget" : null,
    parentElement: {
      getAttribute: (name) =>
        name === "data-testid" ? "invalid test id with spaces" : null,
      parentElement: null,
    },
  };
  const reloadBtn = {
    textContent: "Seite neu laden",
    tagName: "BUTTON",
    value: "",
    parentElement: widget,
    closest: () => null,
    contains: (el) => el === reloadBtn,
    querySelector: () => null,
    getAttribute: () => null,
    hasAttribute: () => false,
    getBoundingClientRect: () => ({ width: 120, height: 36 }),
  };
  const normalBtn = {
    ...reloadBtn,
    textContent: "Entwurf speichern",
    getAttribute: (name) =>
      name === "data-testid" ? "upload-form-save-draft-button" : null,
  };
  const context = {
    window: {
      getComputedStyle: () => ({ display: "block" }),
      location: { href: "https://www.vinted.de/items/new" },
    },
    document: {
      title: "Vinted",
      readyState: "loading",
      addEventListener() {},
      querySelectorAll: (selector) =>
        selector.includes("button") ? [normalBtn, reloadBtn] : [],
    },
  };
  load(context, "globalThis.snapshot = extractDomSnapshot;");
  const result = context.snapshot("reload-context");
  const reloadEntry = result.buttons.find((b) => b.label === "Seite neu laden");
  const draftEntry = result.buttons.find(
    (b) => b.label === "Entwurf speichern",
  );
  assert.deepEqual(Array.from(reloadEntry?.context_testids ?? []), [
    "package-size-widget",
  ]);
  assert.equal(draftEntry?.context_testids, undefined);
});

test("extracts visible modal images for measurement guides without duplicates", () => {
  const guideImg = {
    tagName: "IMG",
    src: "https://static.vinted.com/assets/measurement-guide-top.svg",
    closest: () => null,
    getAttribute: (name) => {
      if (name === "src")
        return "https://static.vinted.com/assets/measurement-guide-top.svg";
      if (name === "alt") return "Messanleitung Oberteil";
      return null;
    },
    getBoundingClientRect: () => ({ width: 320, height: 240 }),
  };
  const hiddenImg = {
    ...guideImg,
    src: "https://static.vinted.com/assets/hidden.svg",
    getAttribute: (name) =>
      name === "src" ? "https://static.vinted.com/assets/hidden.svg" : null,
    getBoundingClientRect: () => ({ width: 0, height: 0 }),
  };
  const context = {
    window: {
      getComputedStyle: () => ({ display: "block" }),
      location: { href: "https://www.vinted.de/items/new" },
    },
    document: {
      title: "Vinted",
      readyState: "loading",
      addEventListener() {},
      querySelectorAll: (selector) =>
        selector.includes("img") ? [guideImg, guideImg, hiddenImg] : [],
    },
  };
  load(context, "globalThis.snapshot = extractDomSnapshot;");
  const result = context.snapshot("guide-modal");
  assert.equal(result.modal_images.length, 1);
  assert.equal(
    result.modal_images[0]?.src,
    "https://static.vinted.com/assets/measurement-guide-top.svg",
  );
  assert.equal(result.modal_images[0]?.alt, "Messanleitung Oberteil");
});

test("exposes and allows clicking the measurements-guide span with trailing period", () => {
  const guideSpan = {
    tagName: "SPAN",
    textContent: "Ratgeber zum Ausmessen.",
    closest: () => null,
    contains: () => false,
    getAttribute: (name) =>
      name === "data-testid" ? "measurements-guide" : null,
    hasAttribute: () => false,
    getBoundingClientRect: () => ({ width: 150, height: 18 }),
  };
  const longLi = {
    tagName: "LI",
    textContent:
      "Schulterweite: Miss die Weite von Schulternaht zu Schulternaht an der Rückseite des Artikels auf einer flachen Unterlage ohne den Stoff zu dehnen.",
    closest: (sel) => (sel === '[role="dialog"]' ? {} : null),
    contains: () => false,
    getAttribute: () => null,
    hasAttribute: () => false,
    getBoundingClientRect: () => ({ width: 320, height: 40 }),
  };
  const context = {
    CSS: { escape: (s) => s },
    window: {
      getComputedStyle: () => ({ display: "inline" }),
      location: { href: "https://www.vinted.de/items/new" },
    },
    document: {
      title: "Vinted",
      readyState: "loading",
      addEventListener() {},
      getElementById: () => null,
      querySelector: (selector) =>
        selector === '[data-testid="measurements-guide"]' ? guideSpan : null,
      querySelectorAll: (selector) => {
        if (selector.includes("measurements-guide")) return [guideSpan];
        if (selector.includes('[role="dialog"] li')) return [longLi];
        return [];
      },
    },
  };
  load(
    context,
    "globalThis.snapshot = extractDomSnapshot; globalThis.findClickable = findClickableTarget; globalThis.allowed = allowedControl;",
  );
  const snap = context.snapshot("guide-present");
  assert.ok(
    snap.buttons.some((b) => b.data_testid === "measurements-guide"),
    "measurements-guide span must appear in snapshot buttons",
  );
  assert.ok(
    snap.open_options.some((o) => o.text.startsWith("Schulterweite:")),
    "longer dialog li instructions (>140 chars) must be extracted",
  );
  assert.equal(context.findClickable("measurements-guide", true), guideSpan);
  assert.equal(context.allowed(guideSpan, "Ratgeber zum Ausmessen"), true);
});
